# Status

**Updated: 2026-12-25.** This file is the resumption point. Read it, then check
`git log`, `specs/001-foundation-vertical-slice/tasks.md`, and the working tree
before trusting anything else.

## The first test version, 0.1.0-rc.1 - 25 December 2026

- **Decided by the owner on 25 December 2026**: publish `0.1.0-rc.1` as a public test version, and let one workflow write releases. [ADR-0008](architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25) has the scope.
- **What changed**: the version, its changelog heading and `release-notes/0.1.0-rc.1.md`. `release-publish.yml` publishes a signed candidate after checking it again ([how](operations/release.md#publish-a-signed-candidate)).
- **Rehearsed**: `release.yml` and `release-sign.yml` passed on `main` on 25 December 2026 ([result](operations/release.md#current-candidate-review)). This is the hosted proof that the entry "A tag can now lead to a signed candidate" below still missed.
- **Published on 25 December 2026** at 12:16 SAST as a pre-release with 23 files ([release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.1), [runs and checksums](operations/release.md#current-candidate-review)). `release-publish.yml` ran twice: once without publishing, once for real. GitHub's digest of every file matches the checked one.
- **Tried from the public page**: the Linux archive passed its checksum and 21 spot checks on PostgreSQL 18.7 and 14.25. The attestation command of the notes was not run from outside GitHub, because this environment cannot reach the Sigstore root of trust. The signing and publishing runs did verify it.
- **Still open for `0.1.0`**: use by hand in Warp, Windows Terminal, a Linux desktop and with a screen reader, the trademark check, a test report through `SECURITY.md`, the immutable releases setting, and the owner's approval of that version.
- **Verification**: recorded in the pull request.

## Only the owner's own pull requests merge on QA alone - 25 December 2026

- **Decided by the owner on 25 December 2026**: the merge rule below covers only pull requests that the owner's GitHub account opened, agents that work for the owner included. Anyone else's, a bot such as Dependabot included, waits for the owner.
- **Why**: the repository is public, and the first wording covered whoever opened a pull request.
- **What changed**: the constitution (1.4.0) and every instruction that names the rule. `CODEOWNERS` asks the owner for a review again. GitHub asks only for pull requests of others, because it never asks an author.
- **Checked**: no workflow merges a pull request, approves one or runs on `pull_request_target`. Auto-merge is allowed in the repository settings, so a person or agent with write access can switch it on for one pull request.
- **Limit**: GitHub does not enforce this. The ruleset asks for no approval.
- **Verification**: recorded in the pull request.

## Every pull request has a QA engineer - 25 December 2026

- **Decided by the owner on 24 December 2026, and for all of Ignatius on 25 December**: every pull request carries tests from a dedicated principal QA engineer, and one that passes every QA check is merged. The owner does not review pull requests. Limited to the owner's own pull requests later that day, see above.
- **What changed**: the constitution (1.3.0), `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md` and the pull request template say it. The [agent playbook](operations/agent-playbook.md#quality-assurance-on-every-pull-request) says what the QA engineer does. The feature train no longer lets a session merge on green checks alone. `.opencode/agent/qa.md` is the role. `CODEOWNERS` no longer asks the owner for a review.
- **Not covered**: tagging, signing and publishing a release still need the owner.
- **Limit**: GitHub does not enforce the QA part. The ruleset asks for the required checks, not for the others and not for the sign-off.
- **Verification**: recorded in the pull request.

## A tag can now lead to a signed candidate - 24 December 2026

- **Question**: where would a release fail if `v0.1.0` were tagged today? The builds, archives, inventories and smoke checks pass. Everything after them failed.
- **What was wrong**, in the order it would have shown:
  - A dropped macOS job ended the rehearsal, because the candidate was named after the run attempt. Four macOS jobs at about three drops in ten mean that three rehearsals in four fail.
  - `release-sign.yml` accepted only a run dispatched on `main`, so never the tag's own run. It then read the inventories from `inventory/`, which the aggregate does not keep. It has never run, so nothing had shown this.
  - A hosted checkout is detached, so the record of a tagged candidate was `blocked`, and a blocked record can never become `ready`.
  - The record named a changelog heading that does not exist, and an evidence file that the readiness check cannot read.
- **What changed**: `release.yml` names the candidate once, in its first job, so running the dropped jobs again completes it. `release-sign.yml` works on `main` and on the tag. `cargo xtask release generate` counts the version's own tag as a clean source. `docs/operations/release.md` has the signing command and the steps from a signed candidate to a ready record.
- **Why the workflow keeps `contents: read`**: asking GitHub for another machine needs `actions: write`, which ADR-0008 does not give to `release.yml`. A person starts the dropped jobs again.
- **Licences**: the archives hold only the binary, and the notices covered 3 of the 172 crates in it. `THIRD_PARTY_LICENSES.txt` covers the rest.
- **Not proven yet**: no hosted run has used these workflows. Rehearse both on `main` before a tag, because a `v*` tag cannot be moved and signing uses the workflow file at the tag.
- **Verification**: recorded in the pull request.

## A terminal is not given SQL that would control it - 24 December 2026

- **What was wrong**: `ddl`, `diff`, `mask-rules`, `partition plan` and `seed` write SQL that must stay exact, so a hostile name in it reached the terminal as it was.
- **What changed**: before any of them prints, `refuse_unprintable_sql` in `src/cli/mod.rs` looks at the text with `first_unprintable_line` in `src/query/value.rs`. On a terminal, text with control or bidirectional characters is refused with exit code `2`, and the message shows the first such line, escaped, around the character. A pipe and a file get the exact text, as before.
- **What still prints**: line breaks, tabs, and a carriage return at the end of a line, because function bodies hold them. A carriage return anywhere else is refused, because what follows it covers what came before.
- **`seed --insert`**: the check runs before the rows are inserted, so a refusal has changed nothing.
- **Decided by the owner on 24 December 2026**: refuse on a terminal, and stay exact everywhere else.
- **The Arabic letter mark** (`U+061C`) is a bidirectional control that the escaping missed everywhere. It is now escaped, and refused here.
- **Not covered**: the formats of `query` and other commands that are made for programs, such as CSV and JSON, stay exact on a terminal too. So does a file that is really the terminal, such as `--output /dev/stdout --force` (such a path is refused since "Commands no longer claim an answer that is wrong or cut" below, except by the commands that write straight to it, such as `seed` and `mask-rules`). Characters that only take no room, such as a zero-width space, still print, because joined emoji and some scripts need them.
- **Verification**: recorded in the pull request.

## Reports escape what the server sends - 24 December 2026

- **What was wrong**: reports wrote names and text from the server as they came, so a table name, a role or a running query could control the terminal or add a line that looks like output. `SECURITY.md` says no value can.
- **What changed**: `ReportText` in `src/query/value.rs` builds a report line by line. `writeln!` into it escapes the whole line, and its `push_str` takes only literals, so a column added later is covered without anyone having to remember it. These reports use it: `activity`, `audit`, `cluster`, `diagram` (cards), `diff` (tree), `fleet`, `growth`, `index-advisor`, `listen`, `maintain progress`, `mask-rules`, `migrate status`, `partition status`, `pool-stats`, `profile-queries`, `replication`, `restore-drill`, `seed` (table), `sync` and `wal-stats`. The Mermaid, DOT and SVG diagrams escape in their own helpers.
- **Found on the way and fixed**: a line break in a name ended a comment in a generated script, and the rest of the name became a statement. Applying a `diff` script could run it. Names in comments are now escaped in `diff`, `seed`, `partition plan`, `ddl`, the batch plan of the table browser, and the reviewed scripts of the activity, audit and publication screens.
- **Output change**: a line break inside a name shows as `\n`, so each record is one line. A quote in a Mermaid table name shows as `'`. The JSON is unchanged and exact.
- **Known gaps, not fixed here**:
  - The statements that `ddl`, `diff`, `seed`, `mask-rules` and `partition plan` write stay exact, so a hostile name still reaches the terminal there (addressed by "A terminal is not given SQL that would control it" above). The CSV of `seed` is exact too.
  - `ignatius growth` still fails when a table has no TOAST table (addressed by "A report no longer fails or shows zero when PostgreSQL has no answer" below).
- **Verification**: recorded in the pull request.

## A setting changed in the client stays off a shared server session - 24 December 2026

- **What was wrong**: the entry of 22 December covered the settings sent while connecting. Every control in the running client still sent `SET`, `RESET` or `set_config` to a server session that a proxy lends to other clients. With `set-session-role` they got another role.
- **Reproduced** with PostgreSQL 18.7 and `tests/support/pooler.rs` with one server session: all 21 setting changes and resets tried were accepted and sent to the shared session, where another client found them. `LISTEN` stayed as well.
- **What changed**: `Session::check_lasts` in `src/postgres/session.rs` asks `what_lasts`, the check of 22 December, before such a change is sent. All setters go through it by `lock_to_set`. The planner settings share one setter, so a new one is covered. The rest of what stays on a session is listed in `Leaves` in `src/postgres/settings.rs`.
  - The owner's decision of 22 December, refuse and not warn, applies here too.
  - `what_lasts` can now ask about any setting that PostgreSQL reports to its client, not only read-only. The second connection asks for a value that differs from the present one, so a session that is already read-only can be asked about as well.
  - `listen`, the client's subscriptions, `migrate apply` and the hypothetical index test are refused too. The lock of `migrate apply` can be released on another session than it was taken on, and then stays. That was not reproduced: the stand-in does not prepare statements again on another session, as PgBouncer does.
- **The connection stays usable**: the refusal in the client is not a connection error, because the client takes one for a lost connection. For the two commands it is one, with exit `4`.
- **Cost on a direct connection**: none. The statement log of `query` and `listen` is the same before and after. A connection with no setting to send learns whether it is direct from the facts that it reads anyway. Behind a proxy, the session keeps the target with its password in memory, to open the second connection when it is needed.
- **Known gaps**:
  - SQL that you type is sent as it is, so a typed `SET` still reaches other clients, and nothing says so.
  - PgBouncer was not available for this work. What it keeps for each client besides read-only is taken from its changelog and imitated by the stand-in.
  - The other gaps of the entry of 22 December.
- **Verification**: `tests/pooler_session_contract.rs`, two tests in `tests/cli_contract.rs` and `tests/terminal_restore.rs`, and unit tests beside `settings.rs`. All but the direct and session-mode test and the unit tests were seen to fail on the old source. The new integration tests pass with PostgreSQL 18.7 and 14.25. Full suite and hosted CI: recorded in the pull request.

## A missing Mac is no longer a failed check - 24 December 2026

- **What was wrong**: GitHub cancels a macOS job that found no machine within 15 minutes, and that showed as a failed check. From 14 to 24 December it happened to 99 of 333 macOS jobs. In 98 of those runs nothing else was red. A single re-run was not a fix: 22 of 54 were dropped again.
- **What changed**: the macOS tests moved to `macos.yml`. `macos-gate.yml` provides the required `Test on macOS` check. It waits, asks for another Mac when GitHub had none, and fails when the tests failed on a Mac. `scripts/await-macos-tests.sh` holds the rule, and `tests/workflow_contract.rs` runs it against made-up answers.
- **Why a workflow of its own**: a run cannot re-run itself, and asking needs `actions: write`. Every other CI job keeps a read-only token.
- **Why not something simpler**: Intel Macs are reported to be dropped too, and a self-hosted runner on a public repository would run strangers' code.
- **Limits**: when GitHub has no Macs, the check stays pending, for up to five and a half hours, and so does a merge. The weekly run no longer includes macOS.

## A report no longer fails or shows zero when PostgreSQL has no answer - 24 December 2026

- **What was wrong**: PostgreSQL answers `NULL` where a report expected a number or a text, and the driver's `row.get` panics on that. `ignatius growth` failed on every database with a table that has no TOAST table.
- **Dropped objects**: a statement lists objects as they were when it began, but `pg_get_indexdef`, `pg_relation_size`, `has_schema_privilege` and their like look at the present and answer `NULL` for an object dropped in between. When the report waits for the lock of the `DROP`, that happens every time. Such an object is now left out in `growth`, `index-advisor`, `partition`, `docs`, `diff`, `ddl`, `snapshot`, the object tree and the definition view.
- **Other roles**: without `pg_read_all_stats` the statistics views hide what other roles do. `profile-queries` and `maintain progress` crashed, and `activity` and `pool-stats` left those sessions out without saying so. They are now listed or counted, as unknown.
- **PostgreSQL 18**: `pg_stat_wal` lost its two time columns, the query failed, and `wal-stats` showed zeros. It now reads the times from `pg_stat_io` there.
- **Wrong statements found on the way and fixed**: the oldest table of the connected database stood next to every database, and a table name in `maintain progress` could come from another database with the same OID.
- **Hypothetical indexes**: `test_hypothetical_index` always crashed with HypoPG installed, because the driver does not read `json` as a string, and it took any index in the plan for the proposed one. Both are fixed, but no key or command reaches it: nothing creates `Effect::TestHypoIndex`.
- **Swept and left alone**: every other query in `src/`. Those columns are `NOT NULL` in the catalogue, wrapped in `COALESCE` or an aggregate that cannot be empty, or already read as an `Option`.
- **Known gaps, not fixed here**:
  - An object dropped during a report can still end it with an error that says `could not open relation with OID` or `cache lookup failed`, when PostgreSQL raises one instead of answering `NULL`. Running the report again works.
  - `index-advisor` hides a failure of its bloat or foreign key query, `wal-stats` one of the standby or archiver query, and `pool-stats` one of the waiting query. The section is then empty (addressed by "Commands no longer claim an answer that is wrong or cut" below).
  - `profile-queries --limit` takes that many statements in no order and sorts them afterwards, so the slowest can be missing (addressed by "Commands no longer claim an answer that is wrong or cut" below).
  - `index-advisor` can call an index redundant that is not: it compares the columns, and not whether the index is unique, partial or only includes a column (addressed by "Commands no longer claim an answer that is wrong or cut" below).
- **Verification**: `tests/report_unknowns_contract.rs`, 15 tests on PostgreSQL 14.25 and 18.7. Each fails without the fix on both. PostgreSQL 15, 16 and 17, and the real HypoPG, were not tried.

## Error messages escape what the server sends - 24 December 2026

- **What was wrong**: `Diagnostic::render_plain` wrote the server's message, detail, hint and call stack to the terminal as they came, for every command. An exception or a table name could control the terminal or forge a line such as `Next:`. The `connect --check` report and the messages of `ignatius maintain` had the same fault. `SECURITY.md` says no value can.
- **What changed**:
  - `render_plain` escapes every part of a diagnostic when it prints it, and so does its `Display`. The fields stay exact, so `--json` is unchanged.
  - `sanitize_lines_for_display` in `src/query/value.rs` escapes text that may run over several lines. It keeps the line breaks and starts each later line with a gutter, because a call stack or a `VACUUM VERBOSE` report on one line could not be read.
  - `Report::render_plain` in `src/diagnostics/doctor.rs` and `write_maintenance_notices` in `src/cli/mod.rs` escape too. `maintain --verbose` also escapes the SQL it says it ran.
- **Known gaps, not fixed here**:
  - The other reports in the entry below still print names or text from the server unescaped (addressed by "Reports escape what the server sends" above). `pool-stats` belongs on that list too, found by reading. `listen` no longer does: its table escapes the payload.
  - `ddl`, `diff`, `seed`, `mask-rules` and `partition` can write SQL that must stay exact. Whether a terminal should refuse such SQL was a decision for the owner (made in "A terminal is not given SQL that would control it" above).
- **Verification**: recorded in the pull request.

## Every workbench screen shows its keys at 80x24, and a sweep of the client - 24 December 2026

- **How it was found**: a release build of `9a9863a` was driven in tmux against PostgreSQL 18.7. The sweep opened every `Ctrl+K` screen at 80x24, 120x40 and 42x12, in Unicode and ASCII, and closed it with `Esc`. None panicked, stayed loading or stayed open.
- **What was wrong**:
  - The five key rows named as a gap below were cut, and so were those of logical replication, server config, data browser, plan diff, schema snapshot and SQL runbook. The tab names of maintenance were cut too.
  - Query performance drew no keys when `pg_stat_statements` is missing. Its reset prompt was cut before `[!] to cancel`.
  - `Model::notices` had no renderer, so a finished export and a saved query were never confirmed on screen.
  - `/` in Results did nothing, against `docs/design/keymap.md`.
  - The profile screen took ten lines of a routine's source and did not say so, so there was nothing to scroll.
  - `execute_maintenance` and `call_routine` took their notices and dropped the operation, which counted them as abandoned. The footer then said so beside the notices themselves.
  - The last tick of the busy clock arrives after the work ends, so an idle header kept a spinner and `0.0 s`.
  - `display_signature` put `SETOF` before what `pg_get_function_result` answers, which already says it.
- **What changed**:
  - Every hand-built key row uses `hint_rows`, or `keycap_rows` where the keys are drawn as keycaps. `modal_inner_layout` takes the keys and gives them their rows, so a modal that uses it cannot cut one.
  - `numbered_tabs` draws the tabs of the routine runner and of maintenance.
  - An export and a save set the footer notice, which the next key clears.
  - `Operation::deliver_statement` hands notices to a caller that shows them itself. Omitted and shortened notices are still owed to the next report.
  - Maintenance and query performance mark the selected row with `>` in ASCII. They, and server activity, escape the names, payloads and statements they show.
- **Limits**: a second row of keys takes one row from the body. In a terminal too short for both, such as 42x12, the last keys are not shown. The workbench footer still names `Esc` where the screen leaves it uncovered.
- **Known gaps found on the way, not fixed here**:
  - A chord whose prerequisite is missing does nothing and does not say why: `d` and `y` with no object selected, `n` with no saved profile, `:` with no watch loop. At 80 columns `v` also shows no sign that recording stopped.
  - The chord guide at 80x24 lists the first 22 keys and does not say that there are more.
  - `Ctrl+K <` with a schema selected offers the schema's name as the table to import into (addressed by "Commands no longer claim an answer that is wrong or cut" below).
  - `SIGINT` or `SIGHUP` sent from outside ends the client without restoring the terminal. `SIGTERM` restores it. `Ctrl+C` typed in the client is a key, not a signal.
  - The tab names of the index advisor, WAL observability and connection pool are still cut at 80x24.
  - The notices of a maintenance run or a routine call do not scroll. At 80x24 `ANALYZE VERBOSE` of a whole database shows two of them. Each says its number and the total.
- **Verification**: recorded in the pull request.

## The routine tables escape what the server sends - 22 December 2026

- **What was wrong**: `ignatius run-routine` and `profile-routine` wrote server text into their tables as it came, so a returned value, a notice, a name or a line of the routine's source could control the terminal or forge output. `SECURITY.md` says no value can.
- **What changed**: `push_line` in `src/routine/mod.rs` writes every line of both tables that holds text, and passes the whole line through `sanitize_for_display`. A field added later is covered without anyone having to remember it. `RoutineCallError` escapes its SQLSTATE as well as its message, for the routine runner screen too. What `plpgsql_check` says is covered, as a finding and as an error.
- **Output change**: a line break inside a value or a notice shows as `\n` and a tab as `\t`, so each record is one line. The profile's invocation SQL keeps its own lines, now all indented. The JSON is unchanged and exact.
- **`--output` with the table format**: the file holds the same escaped text as the terminal. `ignatius query` gives no file to match, because it refuses `--format table --output`: it streams, and a table needs every row first. These commands hold the whole result already, and a table file is read in a terminal too. `--format json` is the exact form.
- **Known gaps found on the way, not fixed here**:
  - Error messages: `Diagnostic::render_plain` prints the server's words as they came, for every command, so a routine that raises an exception still reaches the terminal unescaped (addressed by the entry above).
  - Other reports print names or text from the server unescaped. Seen live on PostgreSQL 18.7: `activity`, `wal-stats`, `audit`, `index-advisor`, `sync`, `replication`, `cluster`, `diff` (tree), `diagram`, `seed` (table) and the messages of `maintain ... --verbose` (addressed by the entry above). By reading alone: `listen`, `maintain progress`, `mask-rules`, `growth`, `partition` and `profile-queries`.
  - `ddl`, `diff` and `seed` write SQL that must stay exact, so a hostile name in it needs a decision, not only an escape.
  - `ignatius listen` panics on every call: the sleep in `run_listen` is created outside the runtime.
  - `ignatius growth` fails when a table has no TOAST table, because `toast_bytes` is NULL then.
  - A notice's `DETAIL` and `HINT` never reach a routine's result. `Session::call_routine` leaves both empty.
- **Verification**: recorded in the pull request.

## Backup, restore, import and export say and do what was asked - 24 December 2026

- **What was wrong**: `pg_dump` and `pg_restore` were started with host, port, user and password only, so the TLS policy did not reach them. `restore` had no production or read-only check. A failed `backup --force` destroyed the last good backup. On PostgreSQL 14 to 16 every drill failed with client tools 17 or later. In TSV, NULL did not survive an import.
- **What changed**:
  - `src/transfer/client_tool.rs` turns a resolved target into the arguments and variables of the tools, and holds the rules about their versions. `src/transfer/backup_file.rs` holds the partial file. `src/cli/client_tools.rs` runs the tools.
  - The tools' messages depend on the server's language, so they do not decide the exit code. After a failure Ignatius connects itself and reports what it finds. This means a second login attempt after a rejected one.
  - The unknown setting is accepted by counting: `pg_restore` always sends it once, so when it counted one error in all, there was no other. The text of the errors is not trusted for this.
  - `Session::execute_import_from` reads the source in 64 KB pieces.
- **Decisions**: `verify-ca` without a root certificate is refused, because libpq has no such check against the system's store. `restore --clean --create` is refused. A TSV export writes `\N`, because an empty field could be NULL or an empty string.
- **Known gaps, not fixed here**:
  - By reading: the import wizard previews a file with the delimiter of its header line but always imports with a comma, so a file with semicolons fails there (addressed by "Commands no longer claim an answer that is wrong or cut" below). Its preview reads the whole file.
  - An export to standard output holds the whole result in memory.
  - By reading: `query --output` and `export --output` with `--force` still replace whatever is at the path, a device included (addressed by "Commands no longer claim an answer that is wrong or cut" below).
- **Not verified**: `pg_restore` 17 or later on PostgreSQL 15 and 16, and macOS and Windows.
- **Verification**: recorded in the pull request.

## `maintain`, `run-routine` and `sync` have no hidden time limit, and `Ctrl+C` cancels - 22 December 2026

- **What was wrong**: the second argument of `session::connect` is the statement timeout, but callers in `src/cli/mod.rs` passed 30 seconds as if it were a connect timeout. PostgreSQL cancelled longer maintenance, routine calls and table copies when no limit was configured. For the destination of `sync`, `--statement-timeout 0` could not lift it, because that flag covers only the source.
- **What changed**: those three commands pass `configured_statement_timeout`, which is `[query] statement-timeout-ms`, as the workbench and plain mode do. It is zero by default, and then nothing is set, so a limit of the server, database or role applies. A flag, connection string, profile or `[connection]` still comes first.
- **Why `[query]` counts**: `docs/support/compatibility.md` already promised that fallback for every connection.
- **`Ctrl+C`**: it used to end `maintain` and `run-routine` but not the command on the server, which the 30 second limit then ended. Without that limit, a `VACUUM FULL` could have kept its lock for hours. `cancel_on_ctrl_c` in `src/cli/mod.rs` now asks PostgreSQL to cancel and waits for its answer. Exit `8` means PostgreSQL confirmed the stop. Exit `4` means it did not, and the message says that the command may still be running. The owner asked for this on 22 December 2026.
- **Kept at 30 seconds**: `listen`, `notify`, `profile-queries`, `index-advisor`, `wal-stats`, `pool-stats`, `mask-rules`, `seed` and `profile-routine`. The first seven read the catalogue or statistics, or send one short statement. `seed` inserts at most 100 rows per statement. The sample call of `profile-routine` has arguments nobody chose, and the report says when it was cut off.
- **Known gaps, not fixed here**:
  - `import`, `export`, `migrate`, `bench`, `analytics` and every other caller that passes `connect_timeout_seconds` have the same defect with a shorter limit, 10 seconds by default. An export of an 11 second query was cancelled after 10 (fixed by the entry on the connect timeout below).
  - `ignatius listen` panics after it subscribes, on every run since it was added. Its wait loop makes a timer outside the async runtime, and its only test covers `--help` (addressed by "`ignatius listen` works" below).
- **Verification**: recorded in the pull request.

## A call never runs another overload than the one chosen - 22 December 2026

- **What was wrong**: a call is SQL text, and PostgreSQL picks the overload from it. For some routines it picked another one, which ran and reported success. With `--rollback false` the wrong routine's changes were kept. The runner, `run-routine` and the sample call of a profile all did it.
- **Which calls**, tried on PostgreSQL 18.7:

  | Chosen | Beside it | What PostgreSQL did |
  | --- | --- | --- |
  | `f(anycompatible)` | `f(text)` | ran the other |
  | `f(anyelement, anyelement DEFAULT 5)` | `f(integer, integer)` | ran the other |
  | `f(anycompatible)` | `f(text, integer DEFAULT 1)` | ran the other |
  | `p(a integer, OUT b text)` | `p(a integer, INOUT b text)` | ran the other, although every value has a type |
  | `f(a.mood)` | `f(b.mood)`, with a search path that reads `mood` differently from when it was listed | ran the other |
  | `s.mood(anycompatible)` | a type `s.mood` | read the call as a cast and ran nothing |
  | `f(anycompatible)` | `f(integer)` | refused it as not unique |
  | `f(VARIADIC anycompatiblearray)` | `f(VARIADIC text[])` | refused it as not unique |
  | `f(integer)` | `f(integer, text DEFAULT 'x')` | refused it as not unique |
  | `f(integer, text DEFAULT 'x')` | `f(integer)` | ran the chosen one |
  | `f(VARIADIC integer[])` | `f(integer)`, either way round | ran the chosen one |
  | `f(anycompatible, integer)` | `f(text, boolean)` | ran the chosen one |

- **What changed**: `src/postgres/overload.rs` finds out which routine a call would run, and `Session::call_routine` refuses with exit `2` when it is not the chosen one. All three callers go through it. The refusal names the other routine. `RoutineSignature` now carries the routine's OID, because a type name can mean another type on another connection.
- **How it is decided**: PostgreSQL's first rule is that a routine with exactly the types of the call wins. When only the chosen one has them, that settles it. Otherwise the server is asked: with `debug_print_parse` on, PostgreSQL sends the client the parse tree, which holds the OID it chose. Parsing runs nothing and works on a read-only connection and for `CALL`. A temporary view would have named the routine too, but needs the right to create one and fires event triggers. `PREPARE` and `EXPLAIN` do not say which overload they chose, and `EXPLAIN` runs an immutable function.
- **Cost**: two `parse tree` entries in the server's log for each call that is asked about, without the values given. That is a call with a polymorphic parameter, or one of two procedures that differ only in `OUT` against `INOUT`, whose name something else in the schema has too.
- **Known gaps**:
  - Before PostgreSQL 16 the parse tree leaves a `CALL` out. There, such a procedure is always refused, even where the call would have reached it.
  - An overload created between the question and the call is not seen.
  - On production with rollback off, the workbench asks after the review is approved, because the answer needs the server. Nothing has run by then.
  - `e` in the runner puts the call into the editor as it is shown. Run from there, it is ordinary SQL and PostgreSQL picks the overload.
- **Verification**: recorded in the pull request.

## `run-routine` refuses an argument that no parameter takes - 22 December 2026

- **What was wrong**: `run-routine f -a typo=5` ignored the name, and the parameter that was meant got its default or `NULL`. With `--rollback false` the routine kept what it wrote with the wrong value, and the command reported success.
- **What changed**: `unused_argument` in `src/routine/mod.rs` finds an argument that no input parameter takes, and `Session::call_routine` refuses the call before anything is sent. The message names the argument and lists what the routine takes, and the exit code is `2`. The rule and the SQL both read `supplied_argument`, so they cannot disagree about which argument a parameter takes.
- **Decisions**, each refused with its own reason:
  - A position past the last input parameter.
  - The name of an `OUT` parameter or of a `RETURNS TABLE` column. A name shared with an input goes to the input.
  - Two values for one parameter, by name and by position or twice the same way. The second kind is found before connecting.
  - A name in the wrong case. The message shows the right spelling, but the call does not run: names are used exactly as typed, and `"MyArg"` and `myarg` can be two parameters of one routine.
- **Known gap**: a parameter without a name is listed as `arg<N>`, and another parameter can really be called that. In `f(arg2 integer, integer)`, `-a arg2=5` gives both parameters the value. Positions tell them apart.
- **Verification**: recorded in the pull request.

## Routine parameters are read from the catalog - 22 December 2026

- **What was wrong**: discovery took apart the text of `pg_get_function_arguments`, and that text does not say whether a word is a name or a type. `f(double precision)` was read as a parameter named `double` of type `precision`, and a quoted name holding a space, a comma or a parenthesis was cut in pieces. Every such call failed. The overloads entry below had put the common types right with a rule inside `parse_routine_arguments`; that function is gone, and the rule with it.
- **What changed**:
  - `discover_routines` in `src/postgres/metadata.rs` reads each parameter's name, mode, type and default from `pg_proc`, still in one query for the whole list. The columns of a `RETURNS TABLE` are listed too, with mode `table`.
  - Names arrive without their quotes, so `-a MyArg=5` reaches a parameter declared `"MyArg"`. The quoted form, which was the only one that worked before, still does. A signature on screen quotes a name that would not read as one.
  - A name such as `"$2"` can only be given its value by position. Matched by name, it would take the value meant for the second parameter.
- **Decision on polymorphic parameters**: a value given to the runner is text without a type, and PostgreSQL cannot work out `anyelement` from one. `call_refusal` in `src/routine/mod.rs` finds that before the call, for the screen and the CLI alike. The arguments tab says so as soon as the routine is shown, and nothing is sent. `e` still loads the call into the editor, where the value can be given a type.
  - It refuses only what PostgreSQL refuses. A default in the same family settles the type, and `anycompatible` falls back to `text`. A live test compares the rule with the server for 23 parameter lists.
  - One call that ran before is now refused: `NULL` for a lone `anyarray` parameter of an SQL function. PostgreSQL takes it only with a cast, and refuses it for PL/pgSQL.
  - A polymorphic argument is written without a cast. A cast to `anyarray` was refused even where a default said which type was meant.
- **Known gaps**:
  - With overloads such as `f(anycompatible)` and `f(text)`, PostgreSQL prefers the exact type, so a call shown for the first ran the second (refused since, see above).
  - `run-routine` ignores a parameter name that the routine does not have, and the parameter that was meant gets its default or `NULL` (refused since, see above).
- **Verification**: recorded in the pull request.

## Each worktree can have its own test servers - 22 December 2026

- **What was wrong**: every checkout used one pair of PostgreSQL servers on ports 55432 and 55433. The live tests use fixed object names, so two gates at once dropped each other's tables. `db up` and `db down` also acted on everyone's servers.
- **What changed**:
  - `IGNATIUS_DEV_PORT` gives a checkout its own pair, for `db up`, `db down`, `db status`, `run`, `sql`, `test`, `verify` and the pre-push hook. The plain server takes that port and TLS the next one. `xtask/src/dev_servers.rs` is the one place that decides, and [local development](operations/local-development.md#servers-for-one-checkout) describes it.
  - Unset, nothing changes: the project is still `ignatius-dev` on 55432 and 55433, for xtask, CI and `docker compose` run by hand.
  - An empty or invalid value is refused. Reading it as unset would let `db down` delete the shared servers.
  - The project name holds a hash of the checkout's path. Two checkouts that pick one port get an error from Docker, not each other's servers.
  - The live TLS tests in `tests/cli_contract.rs` and `tests/terminal_restore.rs` asked for certificate verification only when the address held `55433`. They now always ask for it, and a missing certificate file fails the test. `tests/support/live_tls.rs` holds the rule for both.
- **Known limits**:
  - The variable has to be set for every command. A task without it means the shared pair, `db down` included.
  - `db up` on the shared pair from a second checkout still recreates it with that checkout's certificates.
- **Verification**: recorded in the pull request.

## Maintenance on a chosen table, without the tree's time limits - 22 December 2026

- **What was wrong**: nothing on the maintenance screen (`Ctrl+K >`) set a target. `VACUUM FULL` and `CLUSTER` always covered the whole database and `REINDEX` always failed. Commands ran on the object tree's session, whose 30 second statement timeout and 5 second lock timeout cancelled longer ones.
- **Target**: it starts from the table, partitioned table or materialized view selected in the Object Tree. `t` edits it in the name prompt, through `parse_object_name`. `d` chooses the whole database. `MaintenanceTarget` in `src/ops/mod.rs` keeps "nothing chosen" apart from "whole database", so a cleared name runs nothing.
- **Behaviour changes, accepted by the owner on 22 December 2026**: `Enter` on a freshly opened Maintenance Runner tab used to run `VACUUM` on the whole database, and now needs a table or `d` first. Maintenance runs on the query connection, so its screen stays open until the run ends or `Ctrl+C` stops it.
- **Time limits**: maintenance runs on the query connection, as imports and benchmarks do, under that connection's own limits. Ignatius sets and restores nothing. The screen and the production review show what PostgreSQL reports.
- **Why not a third connection**: a typed password is never kept and a cloud token can expire, so a connection opened later could fail for reasons unrelated to maintenance. The cost is that the query connection is busy until the run ends. As with a benchmark, the screen stays open meanwhile and `Ctrl+C` cancels.
- **Production review**: unchanged. It still compares the reviewed command on acceptance, so a changed target closes it with nothing sent. `REINDEX` without `CONCURRENTLY` on a chosen table now reaches it.
- **Known gap found on the way**: `ignatius maintain` had a 30 second statement timeout of its own. The entry above fixed it.
- **Beside the routine runner**: a maintenance command and a routine call with rollback off both use the user's session. `Model::overlay_holds_session` covers both and the benchmark, so while one runs none of the others starts, and `Ctrl+C` and a lost connection reach the one that is running.
- **Verification**: recorded in the pull request.

## A profile does not call a function that only a trigger can run - 22 December 2026

- **What was wrong**: a profile calls the routine once. PostgreSQL never allows that for a function that returns `trigger` or `event_trigger`, so every such profile said `Sample call: FAILED` and showed a call that cannot run.
- **What changed**:
  - The call is not made for those two return types. The table, the JSON, the workbench profile screen and `--verbose` say so and why. `RoutineSignature::trigger_only_reason` is the one rule.
  - JSON has a new `sample_call_skipped`. Exactly one of `elapsed_ms`, `sample_call_error` and `sample_call_skipped` is set, and says whether the call worked, failed or was not made.
  - `invocation_sql` is `null` when no call was made, and the table leaves that section out.
- **Decisions**:
  - `rolled_back` is `false` when no call was made, because nothing was rolled back. The table then shows no `Rollback`, where `NO` would read as changes that were kept.
  - The workbench shows the line as a plain remark, not as a warning, because there is nothing to fix.
- **Limits**:
  - A function that returns `SETOF trigger` is still called and reported as failed, with the server's reason. PostgreSQL lets one be created, but not called.
  - `ignatius run-routine` still sends a call to a trigger function, and shows the server's refusal.
- **Verification**: recorded in the pull request.

## A profile checks trigger functions and finds the extension in any schema - 22 December 2026

- **What was wrong**: `plpgsql_check` refused every table trigger function, because it was not given a table. It was also called without its schema, so one installed outside the search path failed.
- **What changed**:
  - A trigger function is checked once for each table and set of transition tables that its triggers in `pg_trigger` give, in one statement. A finding names its tables and triggers. Findings that differ only in the table are joined, and the table and the screen name five tables and count the rest.
  - A partition's trigger is a copy of its parent's, so it is not checked again.
  - The call is qualified with the schema in `pg_extension.extnamespace`, through the one identifier quoter.
  - A finding shows the extension's `detail` and `hint`. They often hold the remedy.
- **Decisions**:
  - A function that no trigger uses is still sent to the extension, because a comment in it can name the table. When it is refused, the reason adds that no trigger uses it.
  - When a comment names the table with `relid`, the extension ignores the one it is given. The function is then checked once and its findings name no table, because naming the trigger's would be false.
  - Each trigger is checked with only its own transition tables. A function that reads `OLD TABLE` rows only for `UPDATE` therefore gets an error for its `INSERT` trigger. Passing the names of all its triggers would hide that, but also a real mistake.
  - An event trigger function never gets a table.
- **Limits**:
  - One table that cannot be checked, for example because it stays locked, fails the check for all of them. The report then gives the reason, but not which table.
- **Verification**: recorded in the pull request. The stand-in now returns recorded rows for these cases too, from a schema outside the search path, and the real extension passes the same tests.

## A profile says which analyzer its findings came from - 22 December 2026

- **What was wrong**:
  - An error from the `plpgsql_check` extension was dropped. The built-in analyzer's findings were shown instead, still under `Profiler: plpgsql_check`, because that label only meant the extension was installed. The same happened when the extension ran and found nothing.
  - The code read a column named `stmt`. The extension calls it `statement` (checked in versions 1.16 to 2.12.1), so it was never shown. Its `level` was ignored, so its errors were reported as warnings.
- **What changed**:
  - The report has an `analyzer` and a `plpgsql_check_error`. The table and the workbench screen name the analyzer, and add a line when `plpgsql_check` failed or found nothing. `has_plpgsql_check` still means installed.
  - `level` `error` is an error. The extension's six other levels are kinds of warning and stay warnings.
  - A failed lookup of the extension now fails the profile. It was read as "not installed".
- **Limits**:
  - A routine in another language is refused.
  - The extension's `query` is not shown, nor which kind of warning a finding is.
- **Verification**: recorded in the pull request. The fixture servers and CI do not have the extension: they run a stand-in that returns recorded rows. The same tests pass against the real one, 2.12.1 on PostgreSQL 18.7, in a separate container that `docs/operations/verification.md` describes.

## Overloads are told apart, and a profile says when its call failed - 22 December 2026

- **What was wrong**:
  - `ignatius run-routine` and `profile-routine` called the first routine with the typed name. With several overloads the wrong one could run, and `--rollback false` kept its changes. `p` in the workbench did the same.
  - A profile dropped the error of its sample call and showed `0.00ms` and `Rollback: YES`, as if the call had worked.
- **What changed**:
  - `Session::find_routine` turns the typed text into one routine or refuses it with exit `2`, listing the signatures, before anything is called. Calls and profiles now take that routine, so nothing looks one up by name again.
  - Both commands accept a signature such as `public.f(integer, text)`. The server's `regprocedure` reads the types. The name keeps the meaning it has without a signature: no case folding, and `public` when no schema is typed.
  - Without quotes, `f(integer)` can also be a routine's whole name, as before. Both readings are looked up, and the text is refused if both exist.
  - The table, the JSON and the workbench profile screen give the reason a sample call failed. `elapsed_ms` is then `null`, and the new `sample_call_error` holds the message and SQLSTATE. The exit status stays `0`, because the rest of the report stands.
- **Also fixed, because a chosen signature could not be called**: an unnamed parameter of a type such as `double precision` was read as a parameter named `double`.
- **Behaviour change for the owner to accept**: a script that passes an overloaded name now fails with exit `2` until it passes a signature.
- **Limits**: the sample call passes each default, or NULL, so a routine that needs a value can fail for that reason alone. `plpgsql_check` is now asked about the exact overload, but no test server has that extension, so only the SQL is checked.
- **Verification**: recorded in the pull request.

## The terminal check no longer fails on a macOS kernel flag - 22 December 2026

- **What was wrong**: two full runs on macOS each had one test in `tests/guided_commands_contract.rs` fail after Ctrl+Q with `script exited with exit status: 1`. The client had exited 0 and restored every setting it changed. The test compared `stty -g` exactly, and one bit differed: `lflag` was `200005cb` instead of `5cb`. That bit is `PENDIN`, which the macOS kernel sets whenever a terminal goes from raw back to canonical mode, even with nothing typed. Setting the original attributes again cannot clear it. The next key, read or `select` does.
- **Why it was rare, and new**: with crossterm's default reader, the kernel clears the flag during the restore, because the terminal is registered with kqueue. The `use-dev-tty` reader, on since 22 December 2026, waits in `select` for up to 100 ms at a time on a thread that stops once the client is quitting. If a busy machine makes the quit outlast that wait, nothing clears the flag before the client exits.
- **What changed**: tests only. `tests/support/tty_attributes.rs` ignores `PENDIN` and compares everything else exactly, for both `tests/guided_commands_contract.rs` and `tests/terminal_restore.rs`, which had the same comparison. A failure now prints the client's exit status, both readings and the transcript. The client is unchanged: a shell works normally with the flag set, and `/usr/bin/less` leaves it set too.
- **Verification**, in owned macOS PTYs:
  - Client built with a temporary 150 ms delay before the restore: the flag was left set in 200 of 200 quits with the `use-dev-tty` reader and 0 of 200 with the default reader.
  - Unmodified client, paused for 120 ms just after Ctrl+Q: 5 of 2,660 quits with the `use-dev-tty` reader and 0 of 2,400 with the default reader. Without a pause, 0 of 1,500 with either.
  - Every one of those 205 terminals matched its original attributes exactly after one ordinary line was read. With the flag set, `zsh`, `bash` and `sh` each ran the next typed command.
  - With the delayed client, both tests that had failed did so again under the exact comparison and passed under the corrected one.
  - Full suite and hosted CI: recorded in the pull request.
  - Nobody has tried it by hand in a terminal emulator. Linux readings are still compared whole.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## Six more report screens show every key in ASCII and at 80x24 - 22 December 2026

- **What was wrong**:
  - The index advisor, WAL observability, connection pool, data masking, data sync and synthetic seed screens drew `[↑/↓/j/k]` in ASCII mode. All but WAL observability and connection pool also cut their keys at 80x24.
  - WAL observability drew its column divider, and the import wizard its whole border, with box characters in ASCII mode.
  - On the arguments tab of the routine runner at 80x24, the rollback mode was cut inside `asks first on [PROD]`. A long routine name cut it at any size.
- **What changed**:
  - The six screens lay their keys out with `hint_rows`, as the routine runner does, and name the arrow keys `Up/Down/j/k` in ASCII.
  - The import wizard uses `overlay_block`, as the other overlays do. In Unicode mode its border is now the heavy one they have.
  - The rollback mode has a row of its own. At 40 columns it drops its `Mode:` label, so `[PROD]` still fits. When a long status leaves fewer than ten rows, the rule under the signature goes, not the outcome of a call.
- **Limits**: as below, a second row of keys takes one row from the body, and in a terminal too short for both the last keys are not shown.
- **Known gaps found on the way, not fixed here**:
  - Five hand-built key rows are still cut. At 80x24: schema diagram, server activity, maintenance, query performance and snippet library. At 100x30: server activity, query performance and snippet library. `[Esc] Close` is among the lost keys each time (addressed by "Every workbench screen shows its keys at 80x24" above).
  - The tab titles of the index advisor, WAL observability and connection pool are cut at 80x24, so the third tab is partly or wholly out of view. `[1/2/3]` still opens it.
  - Maintenance and query performance mark the selected row with `▶` in ASCII mode (addressed by the same entry).
  - An empty data sync telemetry tab says to press `[s]`, which does nothing.
- **Verification**: recorded in the pull request.

## The routine runner shows every key at 80x24 and in ASCII - 22 December 2026

- **What was wrong**:
  - The keys of the routine runner stood on one row and were cut where it ended. At 80x24 `[e] Editor` and `[Esc] Close` could not be read, and at 100x30 `[Esc] Close` could not. The third step tab was cut at 80x24.
  - The arrow keys were drawn as `↑/↓` in ASCII mode, on this screen, the security audit, the schema diff and the import wizard.
  - The heading of the routine list was one cell wider than its rows, so the column bars did not line up.
- **What changed**:
  - `hint_rows` in `src/ui/widgets/overlays.rs` puts the keys on as many rows as they need and never parts a key from its label. All four screens use it, because `Up/Down` is wider than the arrows and would have pushed other keys off their single row.
  - The step tabs use shorter labels where the long ones do not fit, down to 40 columns.
- **Limits**: a second row of keys takes one row from the body. In a terminal too short for both, the body keeps its rows and the last keys are not shown.
- **Known gaps found on the way, not fixed here**:
  - Six more screens draw `[↑/↓/j/k]` in ASCII mode: index advisor, WAL observability, connection pool, data masking, data sync and synthetic seed. All but WAL observability and connection pool also cut their keys at 80x24.
  - The import wizard draws its border with box characters in ASCII mode.
  - On the arguments tab at 80x24, the end of the rollback mode is cut, which on production is the `[PROD]` in `asks first on [PROD]`.
- **Verification**: recorded in the pull request.

## The routine list follows the selection, and returned `NULL` is told apart - 22 December 2026

- **What was wrong**:
  - The routine list skipped as many rows as the profile tab had been scrolled, and never followed the selection. With more routines than rows, the selected one was off screen.
  - The profile tab counted its scroll keys but never used the count, so a long report could not be read to its end.
  - `Session::call_routine` turned a returned `NULL` into an empty text. The screen, the `run-routine` table and its JSON showed both the same, against constitution principle VI.
- **What changed**:
  - The list is drawn from the selected routine, as the arguments tab already was, and shows its position and the total. `RoutineRunnerState::profile_scroll` belongs to the profile tab alone, and starts at the top for each new report.
  - A profile row that wraps counts as the rows it takes. The renderer works out the last page and the reducer asks it, so a long report can be read to its end and no key past it is counted.
  - Returned rows hold `Cell`, the type query results use. The screen quotes each value and leaves `NULL` bare, like the arguments above it. The table uses the `[null]` marker of `ignatius query`.
- **Output change in `run-routine --format json`**: a returned `NULL` is `null`, where it was `""`.
- **Limits**: a returned text that is itself `[null]` looks like `NULL` in the table, as it does in `ignatius query`. The JSON tells them apart.
- **Known gap found on the way, not fixed here**: the `run-routine` table writes returned values and notices to the terminal without escaping control characters. `ignatius query` escapes them (addressed by "The routine tables escape what the server sends" above).
- **Verification**: recorded in the pull request.

## The routine runner takes argument values - 22 December 2026

- **What was wrong**: nothing on the screen could set a value, so every call used each parameter's default, or `NULL`. A parameter that was never set looked the same as an empty one.
- **What changed**:
  - On the arguments tab, `v` types a value, `n` sets `NULL` and `u` unsets it. While a value is typed, every printable key and any paste goes into it. `Enter` keeps it and never runs the routine.
  - `NULL` is a value of its own (`RoutineArgument`), so the text `NULL` can be sent too. `bound_argument` in `src/routine/mod.rs` decides what a parameter gets, for the SQL and the screen alike. Set text is shown in quotes, and a parameter with neither a value nor a default reads `not set, sends NULL`.
  - Values are held by position, because an unnamed parameter is listed as `arg<N>` and another can really have that name.
  - Values, the last result and the last profile are cleared when another routine is selected. None of them can change while a request runs, so an answer is never shown beside values it did not come from.
- **The SQL a value becomes**: every value is now one string literal, for the CLI too. Before, a value that began with a quote was sent as raw SQL and could end the call and start another statement. A number was sent bare, so `007` reached a `text` parameter as `7`. A cast to `character` or `bit` kept only the first character. A `VARIADIC` routine could not be called at all.
- **Behaviour change in `run-routine`**: `-a n=1.5` for an `integer` is now refused by PostgreSQL, where it was rounded to `2`. A SQL expression such as `'a' || 'b'` is now passed as that text. One whole SQL string, such as `'it''s'`, still stands for its contents.
- **Decided by the owner on 22 December 2026**: a call still runs when a parameter without a default was never set, and sends `NULL`. The screen says so, but does not refuse.
- **Known gaps**:
  - A parameter with a polymorphic type, such as `anyelement`, cannot be given a value, because a quoted value does not say which type is meant (the entry on routine parameters above says so before the call).
  - `p` profiles with defaults or `NULL`, not with the values set.
  - The routine list does not scroll, so a routine below the last row can be selected but not seen (addressed by the entry above).
  - A returned `NULL` and a returned empty text look the same in the result rows (addressed by the entry above).
- **Verification**: recorded in the pull request.

## The routine runner works with procedures and writes - 22 December 2026

- **What was wrong**:
  - One stored procedure in the database broke the runner. `pg_get_function_result` is NULL for a procedure and was read as text, so `ignatius run-routine` panicked and the workbench list stayed on "Loading routine signatures from pg_proc...".
  - A failed list, call or profile showed nothing on the screen.
  - With rollback off, the workbench sent the call on the object tree's read-only session, so no ordinary write could be kept.
- **What changed**:
  - A procedure has no return type, and `CALL` gets a placeholder for each `OUT` parameter, without which PostgreSQL does not find the procedure.
  - The screen has a status line, and every request is answered once, even when no session is open.
  - A call with rollback off runs on the user's own session. `routine_refusal` in `src/app/update.rs` refuses it beside a running statement, inside an open or failed transaction, and in a read-only session. The production review still comes first. `Ctrl+C` cancels it, and the screen stays open until it ends.
  - `Session::call_routine` holds the SQL gate and asks the server whether a transaction is open, for both modes. With no object tree connection, a rolled back call uses the user's session, and its `ROLLBACK` would have ended the user's transaction.
  - A failed call with rollback on no longer leaves its session in an aborted transaction, which refused everything after it.
  - The workbench calls the overload it shows. It used to look the name up again and take the first match.
- **Decision for the owner**: a call with rollback on stays on the read-only session, so the workbench cannot try out a routine that writes. Moving it to the user's session would allow that, but on `prod` such a call would then take locks and advance sequences with no review.
- **Known gaps**:
  - The workbench has no way to type an argument. A call uses each default, or NULL (addressed by the entry above).
- **Verification**: recorded in the pull request.

## The maintenance screen and routine runner ask on production - 22 December 2026

- **What was wrong**: the maintenance screen showed a `Production Guard` and `p` ticked it, but nothing read it. `Enter` sent `VACUUM FULL` or `CLUSTER` to a production connection at once. The routine runner did the same for a call with rollback off, which `ignatius run-routine` refuses.
- **What changed**: both open the review the import wizard uses, and need the exact database name typed. `MaintenanceKind::needs_production_confirmation` in `src/ops/mod.rs` is the one rule, read by the CLI, the workbench and `Session::execute_maintenance`, which refuses an unconfirmed locking operation by itself. The `p` toggle is gone, because a confirmation that can be left on authorizes runs nobody reviewed.
- **Beyond the CLI**: `CLUSTER` asks too. The CLI has no such command, and it takes the same lock as `VACUUM FULL`.
- **Also changed**: with no live connection, neither screen sends anything. Such a connection has no classification, so it would have passed as not production.
- **Known gaps found on the way**: two about maintenance and two about the routine runner. The two entries above fixed all four.
- **Verification**: recorded in the pull request.

## Production readiness fixes, ADR-0008 trust pipeline, notices and README hero redesign - 22 December 2026

- **What changed**:
  - **Results live running state after failure** (`src/ui/widgets/results.rs`): broadened `previous_cancellation` to `previous_non_success` (`Cancelled | Failed`) so starting a new query after a failed execution (outside a failed transaction) shows `Running` instead of stale `Failed`, or `Previous result` when retained rows remain.
  - **Query Benchmark busy animation** (`src/app/model.rs`): `Model::is_busy_animating` now returns `true` while `query_bench.loading` is `true`, driving the spinner and heartbeat meter.
  - **ER diagram card width** (`src/diagram/mod.rs`): fixed the `" : "` separator width calculation from `+ 2` to `+ 3` so Unicode and ASCII cards retain the last character of their widest row (within the existing 76-column clamp).
  - **Workbench multi-schema diff** (`src/app/model.rs`, `src/app/update.rs`, `src/ui/widgets/overlays.rs`): `schema_diff_open` discovers schemas from the connected `ObjectTree` and defaults to two distinct schemas when available. The `DiffTree` header shows `Compare: <source> -> <target>` (noting same-schema comparisons), and `[a]`/`[b]`/`[x]` cycle source, cycle target, and swap schemas.
  - **Maintenance guard coordination**: our earlier single-use `[p]` maintenance guard was dropped in favor of PR #411's stronger typed-database-name confirmation guard enforced across CLI, workbench, and `Session::execute_maintenance`.
  - **Release workflow `actionlint` fix** (`.github/workflows/release.yml`, `tests/release_contract.rs`): replaced three piped `python --version 2>&1 | grep -Eq '^Python 3(\.|$)'` checks with process substitution (`< <(python --version 2>&1)`) to eliminate ShellCheck `SC2337` warnings.
  - **Third-party notices** (`THIRD_PARTY_NOTICES.md`, `docs/architecture/decisions/0004-tls-and-trust.md`): documented `aws-lc-rs` 1.20.0 / `aws-lc-sys` 0.48.0 attributions (BoringSSL, OpenSSL/SSLeay, `mlkem-native`, `mldsa-native`, Fiat Cryptography, `s2n-bignum`, Jitter Entropy RNG, CC0), bundled `SymbolsNerdFontMono-Regular.ttf` v3.5.1, and vendored `tokio-postgres` 0.7.18 at repository root (attached beside release sidecars without changing the single-binary archive contract).
  - **ADR-0008 trust configuration and signing workflow** (`.github/workflows/release-sign.yml`, `tests/workflow_contract.rs`, `docs/architecture/decisions/0008-packaging-and-release.md`, `docs/operations/release.md`, `release-evidence/README.md`): added a `workflow_dispatch`-only, non-publishing signing and attestation workflow (`actions: read`, `attestations: write`, `contents: read`, `id-token: write`; no `contents: write`), pinned external actions to 40-char commit SHAs, recorded exact Sigstore keyless identity, OIDC issuer, SLSA v1 signer workflow, canonical retention location, lifecycle/revocation/outage policy, and added contract coverage.
  - **Support window and governance re-checks** (`docs/support/compatibility.md`, `docs/product/landscape.md`, `SECURITY.md`): locked `v0.1.0` to PostgreSQL 14-18 (PG 14 best-effort in `0.1.x` after 2026-11-12 upstream EOL, dropped in `0.2.0`; PG 19.0 planned for `0.2.0`), recorded 2026-12-22 `crates.io`/Homebrew/DNS re-checks, and confirmed GitHub API private vulnerability reporting, Dependabot security updates, secret scanning, and push protection remain enabled.
  - **README hero banner redesign** (`scripts/render-banner.py`, `docs/assets/banner-dark.svg`, `docs/assets/banner-light.svg`): replaced the cluttered plaque with a deterministic, zero-dependency 3D isometric emblem (three chamfered stratigraphic plinths pierced by a forged keystone monolith) beside the editorial `Ignatius.` wordmark, horizon rule, subtitle, and aligned colophon, with CSS motion disabled under `prefers-reduced-motion: reduce`.
- **Limits**:
  - `schema_diff_open` still sees only schemas loaded into `model.tree.roots`, and cycling wraps cleanly back to the other slot (same-schema selections are flagged explicitly in the header rather than refused).
  - The banner uses system serif/sans/mono font stacks, so character metrics vary slightly across operating systems (the period after `Ignatius` uses `<tspan>` for cross-platform alignment).
  - Human terminal hand use (`001 T051`/`T052`, installed Warp), screen-reader review (`007 T032`/`T033`), formal trademark/registrar clearance, and live vulnerability submission receipt remain open owner gates.
- **Verification**:
  - **Focused & contract**: `actionlint` (exit `0`), digest-pinned `zizmor v1.32.0` (`No findings to report`), `release_contract` (`89 passed; 0 failed`), `workflow_contract` (`25 passed; 0 failed`), `documentation_matches_the_build` (`26 passed; 0 failed`), `release-notes/validate.sh` (valid blocked record), and byte-identical banner regeneration.
  - **Full suite and hosted CI**: recorded in the pull request (note: local `pre-push` TLS tests hit cert mismatch against another active worktree's container on port `55433`, which was left untouched).

## README rebuilt around recordings - 22 December 2026

- **What changed**: the README leads with what Ignatius is, plays eight recordings, corrects claims the source does not support, and says where the product is going. The banner drops its feature matrix (and is replaced by the isometric keystone monolith banners above).
- **Recordings**: `tour_showcase` in `src/ui/acceptance/tests.rs` presses real keys through `Keymap::resolve` and the reducer, and captures the drawn buffers. `scripts/render-showcase.py --gif-output` turns them into GIFs. Server answers are scripted, timings included, and the README says so.
- **Contract**: `readme_showcase_and_workflow_guide_matches_the_build` requires each recording, its reduced-motion still, alt text and a size limit. The stills may now be on the workbench tour page.
- **Product problems found on the way (historical list from PR #408)**:
  - The workbench schema diff always compares `public` with `public` (fixed above).
  - ER diagram cards lose the last character of their widest row, because `src/diagram/mod.rs` counts the three-character separator as two (fixed above).
  - After a failed run, the Results pane still says `Failed` while the next statement runs (fixed above).
  - The benchmark screen's running marker does not move, because `is_busy_animating` ignores benchmarks (fixed above).
- **Verification**: recorded in PR #408.

## Nothing is left on a pooler's shared server sessions - 22 December 2026

- **What was wrong**: a session setting outlives the client on a proxy that pools by transaction. Read-only and time limits that Ignatius set reached the next client. Opening the client was enough, because its object tree sets them without being asked.
- **Reproduced** with PostgreSQL 18.7 and PgBouncer in transaction mode with four server sessions. Left behind by one run of the old binary, from before the entry on the connect timeout:

  | Run | 1.25.2 | 1.26.2 |
  | --- | --- | --- |
  | the client, no options | read-only, 30 s statement limit, 5 s lock limit | both limits |
  | `query --read-only` | read-only | nothing |
  | `query` with three time limits | all three | all three |
  | `query --search-path` | the search path | nothing |
  | `export --read-only` | read-only, 10 s limit | 10 s limit |
  | `pool-stats` | 30 s limit | 30 s limit |

  With `server_round_robin = 1` the client changed three of the four sessions on 1.25.2. In session mode nothing stayed. A session left read-only refused another client's `INSERT`.
- **What changed**: `connect_candidate` in `src/postgres/session.rs` compares the process ID of the connection handshake with `pg_backend_pid()` before it sets anything. PgBouncer makes the first one up, in every pool mode. If they match, the session is Ignatius's own and gets the same `SET` statements as before, in one request. If not:
  - One data statement in `query` and `export` gets its settings through `Session::begin_statement`, with `SET LOCAL`.
  - The object tree and `fleet` set nothing.
  - Anything else finds out what lasts (`what_lasts`). If the proxy keeps a session for each client, all settings are sent. If it keeps only read-only for each client, `--read-only` alone is accepted. Otherwise a setting that was asked for stops the command with exit `4`, and a limit of `[query]` or of the command itself is left out.
  - A command that only reads the catalogue (`connect_to_read`) goes on without read-only. `ConnectFor` in `src/cli/mod.rs` ties that to the 30 second limit of the entry on the connect timeout. `plan-history capture` goes the same way: it always asks for read-only, and its SQL runs in a `READ ONLY` transaction of its own.
- **Decision by the owner on 22 December 2026**: refuse, not warn. A warning would come after the setting had been sent. The cost is that a profile with `read_only = true` no longer opens the client through a transaction pool on PgBouncer 1.25 or older.
- **How it finds out**: PgBouncer renames prepared statements when it pools by transaction, which one connection can see. A second connection is compared as well, because that can be switched off. The comparison alone was not enough: with two PgBouncer processes on one port, each connection had a session that never changed, and 27 of 60 runs took transaction mode for session mode. With the names, 240 of 240 runs were right, two processes and session mode included.
- **Why the second connection asks for read-only in its startup options**: a proxy that does not keep it for each client refuses or ignores that, so nothing is left behind. Setting it to see what happens would cause the very fault. PgBouncer refuses the time limits there on both versions, so the settings themselves cannot go that way.
- **After it**: 108 runs of 18 kinds, on both versions, with and without rotation and in session mode, left nothing. Scripts with `--read-only` whose write got through on rotating sessions: 24 of 48 on 1.25.2 before and none since, because they are refused; none of 48 on 1.26.2, before and since. On busy pools the check was right in 180 of 180 runs on each version.
- **Cost on a direct connection**: one request more when a single setting is asked for, none for two, and fewer from three on.
- **Known gaps**:
  - A setting changed in the client while it runs (`toggle-read-only`, `set-statement-timeout` and the like) still reaches other clients (fixed in "A setting changed in the client stays off a shared server session" above). So does one typed as `SET`, which is still open.
  - Behind PgBouncer 1.26 with PostgreSQL 18 the proxy could keep a search path, but Ignatius still refuses it.
  - On a session-mode pool with no session free, a setting that has to last is refused after 5 seconds.
  - Several PgBouncer processes with `max_prepared_statements = 0`, or a version that does not rename prepared statements, can still be taken for session mode.
  - Only PgBouncer was tried. A proxy that passes the server's own process ID on would be taken for a direct connection.
- **Verification**: recorded in the pull request. CI has no PgBouncer: `tests/support/pooler.rs` lends server sessions out in the three ways that matter here, and the runs above were by hand.

## `--read-only` holds behind a transaction pooler in `query` and `export` - 22 December 2026

- **What was wrong**: the read-only setting is one request and the statement the next. A proxy that pools by transaction can send them to different server sessions, and then nothing refused the write. PR #436 had just let `--read-only` answer the production check, so the write reached production.
- **Reproduced** with PgBouncer 1.25.2 (`pool_mode = transaction`, four server sessions) before PostgreSQL 18.7, `--environment production --read-only`, no `--allow-write`. Each run read the table back. Writes that got through, out of 10:

  | Statement | Direct | Other clients busy | `server_round_robin = 1` |
  | --- | --- | --- | --- |
  | `query`: `DELETE` | 0 | 6 | 10 |
  | `query`: `WITH ... DELETE` | 0 | 6 | 10 |
  | `query`: `INSERT` | 0 | 8 | 10 |
  | `query --output`: the same three | 0, 0, 0 | 8, 7, 6 | 10, 10, 10 |
  | `export`: `WITH ... DELETE` | 0 | 8 | 0 |
  | `export`: `WITH ... INSERT` | 0 | 7 | 0 |

  `export` with a bare `DELETE` never runs: it is read as a table name and fails with a syntax error. The zeros for `export` in the last column are the order of its requests, not protection.
- **What changed**: `query` and `export` send `BEGIN READ ONLY`, wait for it, then send the one statement and `COMMIT` (`Session::begin_read_only`). The same runs then let no write through. This applies with `--read-only` on any target, not only production, and costs two round trips.
- **Unchanged against a direct server**, old and new binary side by side: output, exit codes and messages of 27 reads, refusals, timeouts and exports, `Ctrl+C`, a failed file write, and time, memory and bytes of a 118 MiB export.
- **Known gaps, not fixed here**:
  - Every other use of `--read-only`, a script included, still relies on the session setting, so a transaction pooler can defeat it (fixed above).
  - The setting stays on the pooled server session. After one `ignatius query --read-only`, inserts by another client of the same pool failed with SQLSTATE `25006`. `statement_timeout` stays there as well. The object tree of the client sets both on every connection (fixed above).
- **Verification**:
  - Live, in CI too: `a_read_only_production_write_is_refused_behind_a_transaction_pooler` puts a relay before the server that forgets session settings between transactions. It fails without the fix. CI has no PgBouncer, so the runs above were by hand.
  - Full suite and hosted CI: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## Production guards, connection parameters and transaction outcomes - 24 December 2026

- **Production guards**: `analytics`, `plan-diff --analyze` and `profile-queries --reset` changed a production target without asking. They now share one check with `query` and `export` (`refuse_production_write`) and take `--allow-write`. In the workbench, an analysed plan comparison and a benchmark with rollback on are refused for a statement that is not a read. The unit test `every_command_declares_its_production_guard` fails for a new command that connects and declares no guard, or that takes SQL and has no flag.
- **Connection parameters**: one table (`REFUSED_PARAMETERS`) says what is refused, from which variable, and which values are harmless. `options` is read in `connection/options.rs`, which applies the five settings this client has and refuses the rest by name, never by value. The remaining notes go to standard error from `authenticate_target`, which every command passes.
- **Messages and history**: a malformed connection string is never repeated. The single redaction also covers a PostgreSQL URI whose password holds a raw `/`, `?` or `#`, and the history refuses a statement in which it finds something.
- **Transaction outcome**: the vendored driver exposes the command tag. A statement that did not ask for a rollback and was answered with `ROLLBACK` ends as `RolledBack`, in the editor, plain mode, scripts and the history.
- **Ended sessions**: `from_query_error` now gives every command the same answer when the server ends the session: a connection failure, exit `4`.
- **Signals**: the full-screen client waits for SIGTERM, SIGINT and SIGHUP on Unix. A terminal that is already gone no longer costs the last checkpoint or causes a panic on the way out.
- **Not changed**: `notify` sends without asking on a production target, although a typed `NOTIFY` is held for confirmation (addressed by "Commands no longer claim an answer that is wrong or cut" below). `replication` and any other parameter without effect only get a note.
- **Known gap**: after a statement that returns rows, the client asks PostgreSQL for the column types with a request of its own. If that request fails inside an open transaction, for example because the statement itself changed `search_path`, PostgreSQL ends the transaction. The `COMMIT` is now reported as rolled back, but the request still causes it (addressed by "Commands no longer claim an answer that is wrong or cut" below).
- **Verification**:
  - Focused, on PostgreSQL 18.7 and 14: `tests/guards_and_connection_contract.rs`, nine tests. All nine fail with the binary of `9a9863a`.
  - Focused, on Linux: `sigint_and_sighup_restore_the_terminal_and_keep_the_draft` runs the client in a pty. It fails with the same old binary.
  - Live on 18.7, old and new binary side by side: the guards, the reset with `pg_stat_statements` loaded, a typed `COMMIT` in plain mode and in the editor, and a terminated backend during `migrate apply` and `run-routine`.
  - Unverified: macOS, hosted providers that read `options`, and a hangup from a real terminal emulator (a closed pty was used).
  - Full suite and hosted CI: recorded in the pull request.

## `--read-only` answers the production check - 22 December 2026

- **What was wrong**: the refusal in `query`, `export` and `bench` suggested `--read-only`, but the check ignored it, so following the advice gave the same refusal.
- **What changed**: `query` and `export` accept it for one data statement (`query::read_only_session_binds`). The message says when it is not enough. `bench` stays strict and no longer suggests it.
- **Why not for everything**: with `--read-only` on PostgreSQL 18.7, `BEGIN READ WRITE; DELETE ...`, `SET default_transaction_read_only = off; DELETE ...` and a `DO` block that commits first each deleted a row, and `VACUUM FULL` and `REINDEX` ran.
- **Behaviour change**: with `--read-only`, or a profile that sets `read_only`, one write statement now reaches the server and fails with exit `7`, where it was refused with exit `2` before connecting.
- **Limit**: through a proxy that pools by transaction, the setting and the statement can reach different server sessions. This was not tested (tested and fixed above).
- **Verification**:
  - Focused: `read_only_answers_the_production_check_only_where_the_server_enforces_it` and `a_read_only_session_binds_only_a_single_data_statement`.
  - Live: `an_export_that_writes_to_production_changes_data_only_when_asked` covers `export --read-only`.
  - Full suite and hosted CI: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## `migrate`, `diff` and `ddl` say what they did - 24 December 2026

- **`migrate`, what was wrong**: `ABORT;` in a file rolled it back and the ledger still recorded it as applied. `END;` committed the first half. A `SET search_path` or `SET ROLE` reached the next file. A ledger outside the `search_path` read as empty, and `apply` made a second one.
- **`migrate`, what changed**: pending files are read for transaction control before anything runs (`migrate::transaction_control`, on the statement splitter), and `pg_current_xact_id()` is compared after each file. Role and settings go back to their starting values before the ledger row is written. The ledger's schema is resolved once (`migrate::Ledger`) and every use is qualified.
- **`migrate`, behaviour change**: a file that relied on an earlier file's `SET` must set it itself. A role whose `search_path` does not reach the ledger is refused with exit `2`.
- **`diff`, what was wrong**: constraints and indexes were compared by name, so a changed one was "identical". A schema that does not exist read as empty, which made a script that drops every table of the other side. A composite key gave two `PRIMARY KEY` clauses, a partial unique index gave a stricter `UNIQUE` column, and the script named the target schema, which already had the wanted shape.
- **`diff`, what changed**: definitions are read with the `search_path` set to the schema itself, in one read-only transaction, so two schemas with other names compare as text. The script is ordered by what needs what. It drops and makes again what relies on something that changes, such as a foreign key to a changed key. Sequences are compared, because a `serial` column needs one. The output says "No differences in ..." and lists what was not compared.
- **`diff`, behaviour change**: the script is for the source schema. `DROP TABLE` has no `CASCADE`. In JSON, tables also count constraint and index changes, and `not_compared`, `tables_left_out`, `dropped_partitions` and `only_in_target_and_not_created` are new.
- **`diff`, found by QA**: a cast cut off a text that was too long for its new type, and `DROP TABLE` took partitions that no output named. The first is an error now, the second is listed. PostgreSQL rounds a number or a time to a lower precision without a word, so a comment in the script says it. Four orders of changes that PostgreSQL refuses were corrected (`tests/qa_schema_contract.rs`).
- **`ddl`, what changed**: objects follow `pg_depend`, and statements that need several objects come after all of them (`src/postgres/ddl.rs`). `pg_dump` of a schema and of the copy that its script made differed only in the four things the script had named.
- **Known gaps**: a script that needs a type or function of the target says so and does not create it. In one database, a foreign key of the target to a table of the source schema still shows as a difference after the script when both schemas have that table.
- **Verification**:
  - `tests/migration_contract.rs` and `tests/schema_script_contract.rs` on PostgreSQL 18.7 and 14.25. The second applies the scripts and compares again, in both directions.
  - Full suite and hosted CI: recorded in the pull request.

## Export asks before a query changes production - 22 December 2026

- **What was wrong**: `COPY (WITH d AS (DELETE ... RETURNING *) SELECT ...) TO STDOUT` changes data, and `ignatius export` sent it to a production-classified target with no confirmation. `ignatius query` refuses the same text.
- **What changed**: `export` uses the same classifier and the same refusal, exit `2` before authenticating or connecting, with `--allow-write` as the way through. `transfer::export_query` skips opening parentheses and comments first, because the classifier would read `(SELECT 1)` as a write. A table name is always a read.
- **Behaviour change**: a script that exports such a query from production now needs `--allow-write`.
- **Limits**: the classifier is advisory. A `WITH` query that only mentions `update`, as in `FOR UPDATE` or a string, is refused too, and a function that writes is not noticed.
- **Verification**:
  - Focused: `an_export_that_writes_to_production_is_refused_until_it_is_asked_for` runs the binary against an address nothing listens on, over three writes and nine reads or tables. `the_exported_query_starts_at_its_first_keyword` covers the skipping.
  - Live: `an_export_that_writes_to_production_changes_data_only_when_asked` runs a delete against the disposable server. Refused, or with `--read-only`, no row changes and no file is written. With `--allow-write` alone, the rows are exported and gone.
  - Full suite and hosted CI: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## A key pressed during a resize is no longer left unread - 22 December 2026

- **What was wrong**: crossterm 0.29.0's default Unix reader waits for keys and resize signals together, edge-triggered. When both were ready and it handled the signal first, it returned without reading the key, which then waited for the next one ([crossterm issue 1126](https://github.com/crossterm-rs/crossterm/issues/1126)). It was found after `a_named_parameter_draft_offers_only_standalone_watch_in_prepare` timed out waiting for Ctrl+Q on hosted Linux. That run fits this cause, but its log cannot prove it.
- **What changed**: crossterm's `use-dev-tty` feature selects its level-triggered reader. That reader never reads on a zero timeout, so the drain after the startup background-colour query now waits 1 ms.
- **Limits**: Windows uses a different reader and is unchanged. Any new `event::poll` call must pass a non-zero timeout.
- **Verification**:
  - Owned macOS PTY, without the fix: `a_key_that_arrives_with_a_resize_takes_effect_without_another_key` failed, with Esc unread and the palette still open after 8 seconds.
  - Full suite and hosted CI with the fix: recorded in the pull request.
  - Nobody has tried it by hand in a terminal emulator.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## The connect timeout no longer limits statements - 22 December 2026

- **What was wrong**: the callers of `session::connect_reported` in `src/cli/mod.rs` passed `connect_timeout_seconds`, 10 by default, as the statement timeout. A migration, import or export that needed longer could never finish.
- **What changed**: each caller now names one of two limits, and none of them is the connect timeout.
  - `configured_statement_timeout`, which is none by default, for the user's own work: `import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse`, `plan-diff` and `restore-drill`.
  - `catalogue_statement_timeout`, 30 seconds as for the object tree, for commands that read the catalogue: `activity`, `audit`, `cluster`, `ddl`, `diagram`, `diff`, `docs`, `growth`, `partition`, `replication`, `snapshot`, the other `migrate` actions and `plan-history capture`, which holds its own statements to 10 seconds.
- **`migrate apply`**: each lock wait inside a migration stays limited to 5 seconds. A migration that has its locks now keeps them for as long as it runs. The wait for another runner's advisory lock has no limit now. `--lock-timeout` sets one.
- **`Ctrl+C`**: the commands that lost their limit now go through `cancel_on_ctrl_c`, except `restore-drill`. `Session::run_cancellable` admits one step at a time, so nothing starts after a request. A cancelled runbook writes its report and exits `8`. Printing an export can still be interrupted, which listening for `Ctrl+C` would otherwise have prevented.
- **With `export --read-only`**: the transaction of its own (the entry on transaction poolers) is part of that work, in `copy_until_answered`. After a request to cancel, `BEGIN READ ONLY` is not followed by the `COPY`. When the `COMMIT` is not confirmed, the export fails: nothing is printed, and only a `.partial` file is left.
- **Known gaps, not fixed here**:
  - `Ctrl+C` on `restore-drill` ends the client and `pg_restore`. PostgreSQL finishes a `CREATE DATABASE` or `DROP DATABASE` that is running, and the scratch database can stay behind.
  - `ignatius growth` fails with exit `70` when the database has a table without a TOAST relation, such as one with only integer columns. `pg_total_relation_size` returns `NULL` for it and `src/postgres/growth.rs` reads a number.
  - A request that arrives while `import` or `migrate apply` waits in `COMMIT` for a synchronous standby ends only that wait. The change is kept, perhaps not yet replicated, and reported as done. `sync` avoids that with `admit_commit`.
- **Verification**: recorded in the pull request.

## `sync` copies what it says - 24 December 2026

- **What was wrong**: `ignatius sync` could report `COMPLETED` when the destination did not hold the source rows. Columns were matched by position, destination triggers changed rows, a role under row-level security sent only its own rows, each table had its own snapshot, and `--table` could mean several tables or none.
- **What changed**:
  - `src/sync/preflight.rs` holds the checks and the choice of tables. It is free of I/O. `src/postgres/sync_tables.rs` reads what they need from each server.
  - The source is read in one `REPEATABLE READ READ ONLY` transaction. Its locks are taken before the snapshot, so no table can change between the check and the copy. The destination is checked once before it is touched and again under its locks.
  - Both transactions set `row_security = off`, so PostgreSQL itself refuses to filter rows.
  - A partitioned table is one table, copied through its parent. Partitions are never listed beside it. For plain tables, `TRUNCATE` and the dry-run count use `ONLY`.
  - `seed` uses the same choice of tables, leaves generated columns out, starts integer keys after the existing rows and refuses types without values.
- **Two defaults that are easy to change**: `refuse_triggers` and `refuse_filtered_rows` in `src/sync/preflight.rs`. Triggers have an option, `--allow-triggers`. Row-level security has none.
- **Not done**:
  - Sequences are named in the report and not advanced.
  - `seed` still fails on unique columns that are not integer keys, on `CHECK` constraints and on foreign keys to tables outside the run.
  - The workbench screen shows the plan only, and says so. It never ran a sync.
- **Verification**: recorded in the pull request.

## `Ctrl+C` stops `sync` on both servers - 22 December 2026

- **What was wrong**: `Ctrl+C` ended the client only. The current statement went on, and a `TRUNCATE` waiting for its lock stayed in the queue, so new readers of that table waited behind it.
- **What changed**:
  - `StatementCancellation` in `src/postgres/session.rs` can hold a statement on each of two servers, and asks both. `sync` goes through `cancel_on_ctrl_c`, as `maintain` and `run-routine` do, with the same exit codes.
  - The pipeline drops what is still running and sends `ROLLBACK` to the destination and an empty query to the source. PostgreSQL answers those only after the earlier statements ended, so the two answers are the confirmation. Exit `8` needs both.
  - A dry run and the search for tables can be cancelled too. They use only the source.
- **The commit**: `admit_commit` settles under one lock whether a cancellation or the `COMMIT` came first. After that no cancel request is sent. One that arrived while the commit waited for a synchronous standby would only end that wait: the commit stays, perhaps not yet replicated. `Ctrl+C` then waits for the answer, and a second one exits `4` with the outcome unknown.
- **A driver defect found on the way, and fixed**: the vendored driver started `COPY ... FROM STDIN` with a `Sync` of its own and ended it with a second one. When PostgreSQL refused or cancelled the COPY before it asked for data, both were answered, and the driver closed the connection. A `sync` cancelled while its destination COPY waited for a lock could then not be confirmed. A workbench import refused for the same kind of reason lost the session. Each COPY now sends one, as `vendor/README.md` describes.
- **Limits**:
  - A commit held up by deferred triggers cannot be cancelled from `sync`. `pg_cancel_backend` can.
  - While `sync` still connects, `Ctrl+C` ends the client at once, as for `maintain`. No statement of the sync has been sent then.
- **Verification**: recorded in the pull request.

## A password hashing alert was a function name - 22 December 2026

- **What was wrong**: code-scanning alert 119 (`rust/weak-sensitive-data-hashing`, high) said a password reached the SHA-256 in `src/platform/reviewed.rs`. It was a false positive. CodeQL took the call to `password_action` in `src/app/update.rs` for a password because of its name, and followed the returned effects into `Effect::SaveQuery`. That function returns only `Reconnect`, `Quit` or nothing, and the hash identifies the text of saved query files.
- **What changed**: the function is now `reconnect_prompt_action`. Behaviour is the same, no query is excluded and no alert is dismissed. The typed password keeps its name inside the function, so CodeQL still sees it.
- **Verification**: recorded in the pull request.

## Commands no longer claim an answer that is wrong or cut - 24 December 2026

- **JSON with two columns of one name**: refused, in `query` (stdout and `--output`), the JSON copies and exports of the Results pane, and `result-diff` when it reads a file. Refusing was chosen over a made-up name such as `id_2`: a script could take that for a real column, and SQL INSERT output already refused the same result. The JSON of `analytics` lists columns in an array and lost nothing.
- **Parquet**: `analytics` writes no file when the result was cut at `max-buffered-rows`.
- **Paging**: a cursor holds the sort value next to the primary key (`SortAnchor` in `src/crud/mod.rs`). `browse --after` knows only the key and reads the value of that row first. A page that failed to load leaves the screen with the sort and cursors of the page it shows.
- **`index-advisor`**: the rules are in `redundant_indexes` in `src/advisor/mod.rs`, away from the query. Of two indexes that cover each other only one is listed, and an index named as the cover of another is not called unused. The health score no longer wraps around above 85 findings.
- **Reports with a failed part**: `src/telemetry/missing.rs` holds the reason, for `index-advisor`, `wal-stats` and `pool-stats`.
- **Signals**: the drafted statement selects from `pg_stat_activity` by PID and start times. When PostgreSQL hides the start time from the role there is no statement, only the reason. `Impact::EndsSession` in `src/query/classify.rs` makes production ask for `pg_terminate_backend`. `pg_cancel_backend` does not ask.
- **Hypothetical index test**: `CHANGELOG.md`, the key guide and the help no longer promise it. Nothing reaches it.
- **Column types in a transaction**: `describe_columns` in `src/postgres/session.rs` sends its `prepare` only when the server is idle after the statement. The driver copy now tells that from the answer. In a transaction the numbers of the types come with the rows, and only built-in ones have a name here. `refuse_in_open_transaction` keeps the requests of the screens out of it when they share the connection, except those of the activity list and the schema snapshot.
- **`BEGIN ATOMIC` bodies**: the lexer in `src/query/statements.rs` follows `CREATE [OR REPLACE] FUNCTION | PROCEDURE` up to its body. The `END` that closes it is the one that stands where a statement would begin, so neither `CASE` nor a column called `end` is counted. `migrate` used to count for itself and now relies on this.
- **Import wizard**: the preview hands over the delimiter it used (`ImportPreview::delimiter`). The target is the table selected in the object tree, with its schema.
- **`--output --force`**: `check_replaceable` in `src/query/export.rs` lets an export replace a regular file and nothing else. It looks when the export begins and again before the move. `docs` and `lint` use it too, and `backup` has its own check. Commands that write a report with `std::fs::write` replace nothing and do not use it.
- **`notify`**: the command goes through `refuse_production_write`, the check of `query`. The screen has no review for a notification, so on production it sends none.
- **`mask-rules --format sql`**: a view has the schema of its table in its name.
- **Known gaps, not fixed here**:
  - Rows of an inheritance parent and its children can share a key, and paging the parent can then miss one.
  - `Ctrl+K` wraps such as `to_jsonb(sub.*)` run on the server, where a `jsonb` object also keeps one value for each name.
  - A `CREATE RULE` with several actions in parentheses is still split at their semicolons, so it fails with a syntax error and no rule is made.
  - The last seconds of `docs/assets/motion/lock-chains.gif` show the statement as it was before.
- **Verification**: `tests/complete_answers_contract.rs`, 13 tests on PostgreSQL 14.25 and 18.7. The standby lag was checked against a real standby, and `profile-queries` with the real extension, both on 18.7. `tests/release_leftovers_contract.rs`, 6 tests on both versions, and unit tests for the lexer, the export and the two screens cover the six points from the column types on. PostgreSQL 15, 16 and 17 and a PgBouncer console were not tried.

## `ignatius listen` works - 22 December 2026

- **What was wrong**: `ignatius listen` subscribed and then panicked with exit `101`, on every run since it was added. `run_listen` in `src/cli/mod.rs` made its timer before entering the async runtime. The only test ran `--help`.
- **What changed**: the connection, the subscription and the wait run in one async block. The other `block_on` calls in `src/cli/` were read for the same mistake: each takes an `async` block or an `async fn`, so none has it.
- **Found by running it, and fixed too**:
  - `Ctrl+C` ended the process and lost everything captured, `--output` included. It now writes what arrived and exits `8`, as an interrupted `ignatius query` does.
  - A connection closed by the server waited out the timeout and exited `0`. It now ends at once with exit `4`, writes what arrived and says that notifications may be missing.
  - A connection that stopped answering without closing hung for good, past `--timeout`. When the wait ends the server is now asked once more, for at most the connect timeout, 10 seconds by default. No answer is exit `4`.
  - A very large `--timeout` panicked.
  - The table wrote payloads to the terminal as they came. Any role that can connect can send one, so control characters are now escaped. `jsonl` and `plain` stay exact.
- **Known gaps, not fixed here**:
  - Only the newest 500 notifications are kept, and nothing says that older ones were dropped. 600 sent at once gave the last 500 and exit `0`. The limit is in `establish` in `src/postgres/session.rs`, which the workbench shares.
  - Nothing is shown until the wait ends.
  - An `--output` path that cannot be written is only noticed at the end, and what was captured is lost with it.
  - The message for a lost connection does not repeat the server's reason, such as an administrator's command. The connection task discards it.
- **Verification**: recorded in the pull request.

## CodeQL blocks a merge to main - 22 December 2026

- **What changed**: the owner asked for CodeQL to be required, and the `main` ruleset (`22835887`) now lists `CodeQL` and the three `Analyze (...)` checks, 17 contexts in all. Before, auto-merge could merge a pull request while CodeQL was running or had failed. [Verification](operations/verification.md) says why all four are needed.
- **Limits**: a stacked pull request gets no CodeQL result until it targets `main` and has a new push. `PostgreSQL 15`/`16`/`17` and `GitHub Actions security audit` are still not required.
- **Verification**: recorded in the pull request.

## TSV files have a header unless told otherwise - 21 December 2026

- **What was wrong**: `--no-header` says a file has a header by default, but TSV ignored it. On PostgreSQL 18.7, `import --format tsv` committed the header line as a row in a table of text columns, and `export --format tsv` wrote no header.
- **What changed**: an import drops the first line before `COPY`, on every version, and says so on stderr. An export asks `COPY` for the header. PostgreSQL 14 cannot write one, so there the export is refused with exit `2` and points to `--no-header`.
- **Behaviour change for the owner to accept**: a script that imports a TSV file with no header, without `--no-header`, now loses its first row, with the stderr note as the only sign. A script that reads a TSV export now gets a header line. The changelog says so.
- **Limits**: a header is not compared with the table's columns, as with CSV.
- **Verification**:
  - Live PostgreSQL 18.7: `a_tsv_header_is_written_on_export_and_skipped_on_import` round-trips a tab in a column name, a line break and a NULL. `a_tsv_import_says_when_it_skips_the_first_line` checks the note through the binary, as a dry run.
  - Focused: unit tests for where the header line ends and for the refusal on 14.
  - Full suite and hosted CI, which runs PostgreSQL 14-18: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## Export reads its argument as a query or a table - 21 December 2026

- **What was wrong**: `ignatius export` took text for a query only if it began with `select`, `SELECT`, `with` or `WITH`, with no word boundary. `Select ...`, `(SELECT ...)`, `TABLE t`, `VALUES ...`, a leading or trailing comment, a table named like `withdrawals` and a quoted name without a schema all failed. A trailing `--` comment could also swallow the wrapper's closing parenthesis, so `SELECT 1) TO STDOUT --` ran as typed.
- **What changed**: `export_source` in `src/transfer/mod.rs` reads the opening word past comments and parentheses, and checks what follows it. It uses the shared statement scanner, so an unclosed quote or a second statement is refused with exit `2` before connecting. The closing parenthesis goes on its own line after a trailing comment.
- **Kept on purpose**: an unqualified name is matched exactly, and a dotted name is folded by PostgreSQL and may carry a column list, as before.
- **Limits**: an unquoted table name that reads as a query, such as `table list`, now needs quotes. `INSERT`, `UPDATE` and `DELETE ... RETURNING` are still not accepted. A `WITH` that modifies data still is, as before, with no production confirmation.
- **Verification**:
  - Live PostgreSQL 18.7: 39 arguments were run through the old and new binaries. Everything that worked before gives the same result, except `SELECT 1) TO STDOUT --`, which is now a syntax error. `an_export_reads_queries_and_table_names_as_postgresql_does` covers twelve shapes.
  - Focused: unit tests for both readings and the refusals, and `an_unreadable_export_argument_is_refused_before_connecting` in `tests/cli_contract.rs`.
  - Full suite and hosted CI: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.

## Import and export refuse formats they never supported - 21 December 2026

- **What was wrong**: `ignatius import` and `ignatius export` listed `jsonl` and `sql` as formats, but both were sent to PostgreSQL as CSV `COPY`. Nothing tested them. On PostgreSQL 18.7, a JSON lines import into a one-column table dropped the first row, stored the second as `{note:y}` and reported success. A file of `INSERT` statements imported `0` rows with exit `0`. Both export formats wrote CSV.
- **What changed**: both formats are refused with exit `2` before the file is read, a connection is made or an output file is created, and the message names the command to use instead. They are gone from `--help` and from `TransferFormat`, so no `COPY` builder can produce them. The import wizard only ever used CSV and is unaffected.
- **Limits**: there is no JSON lines import. `docs/architecture/pgadmin-parity-plan.md` lists both formats as open; implementing them is an owner decision. Data already imported this way is not detected or repaired.
- **Known gaps found on the way**: `import --format tsv` stored the header line as a data row and `export --format tsv` never wrote one (addressed by the TSV header entry above). `ignatius export` also read its argument by prefix (addressed by the entry above).
- **Verification**:
  - Focused: `import_and_export_refuse_formats_copy_cannot_carry` in `tests/cli_contract.rs` checks the refusals against an address nothing listens on, that no output file is created, that an existing one is kept under `--force`, and that `--help` no longer offers either format.
  - Live PostgreSQL 18.7: the old and new binaries were run side by side. The old one gave the results above and the new one refused all four. CSV import and export and binary export still work.
  - Full suite and hosted CI: recorded in the pull request.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.
  - Unverified: nothing here touches the terminal client, so it was not opened.

## Copy refusals give their real reason - 21 December 2026

- **What changed**: copying from a column whose visible values are all NULL now says there are no non-NULL values, where it told the user to focus a text cell. A copy whose generated text is over the limit now says so without a size, where it reported the limit plus one as if measured. `copy_refusal` in `src/app/update.rs` is the one place a builder's reason becomes a notice.
- **Limits**: a builder's size refusal is recognised by its wording, which must end in "the 1 MiB limit".
- **Verification**:
  - Focused: one test over four all-NULL column copies and five oversized copies. It failed before the fix with the old message.
  - No database behaviour changes, so there is no new live test.
  - Full suite (`cargo xtask verify`, pre-push hook, on `4eea78c7`): `3,466` tests passed, `0` failed, `0` ignored, including the real-PTY tests and plain and TLS PostgreSQL 18.7. Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Unverified: the notices in a real terminal.

## Row-lock and set-operation toggles read `WITH` by position - 21 December 2026

The row-lock, `NOWAIT`, `SKIP LOCKED` and `UNION`, `INTERSECT` and `EXCEPT` `ALL` toggles now decide whether a `WITH` is read-only with `with_modifies_data`, the check the query wraps use. Their own check, which looked for a write keyword anywhere at the top level, is gone.

- **Now refused**: a `WITH` whose CTE body modifies data. PostgreSQL accepts such a statement with a lock clause or a set operation, so this is the documented read-only contract, not a server limit.
- **Now accepted**: a read-only `WITH` that already ends in `FOR UPDATE` or `FOR NO KEY UPDATE`, or that uses a name such as `update`. The old check counted those words as a write, so the clause could not be removed and `NOWAIT` and `SKIP LOCKED` could not be toggled.
- **Also fixed**: `with_modifies_data` did not look past a `SEARCH` or `CYCLE` clause, so the wraps that read rows accepted `WITH RECURSIVE ... SEARCH ... DELETE`. The old toggle check did refuse that shape, so reuse alone would have been a regression. The `UNION ALL` and `FOR UPDATE` refusals now say read-only `WITH`.
- **Limits**: a column definition list that starts with a write keyword, such as `AS (delete integer)`, makes a `WITH` look like a write and is refused. Names written as `U&"..."` in a `SEARCH` or `CYCLE` clause are not read, so a write after one is missed. The toggles assume `standard_conforming_strings` is on.
- **Verification**:
  - Focused: `query::statement_ops` unit tests. Four new tests failed before the fix and pass after it.
  - Live PostgreSQL 18.7: `row_lock_and_set_op_toggles_read_with_statements_as_live_postgresql_does` passed. It runs each edited statement, and shows the server deleting rows for the refused `SEARCH` and `CYCLE` shapes.
  - Full suite (`cargo xtask verify`, pre-push hook, before these numbers were added here): `3,470` tests passed, `0` failed, `0` ignored, including the real-PTY tests and plain and TLS PostgreSQL 18.7. Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo xtask security`): `4` gates passed. `actionlint` failed on `.github/workflows/release.yml`, as on 19 December; this change does not touch it. `zizmor`, `gitleaks` and `cargo-deny` were skipped (no Docker daemon from the sandbox, tools not on PATH).
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.
  - Unverified: PostgreSQL 14-17, MSRV 1.90, Windows and Linux builds (hosted CI), and use in a real terminal.

## Tables and columns named by keywords - 21 December 2026

- **What changed**: `src/query/update.rs`, which finds the table and columns behind a result, read every clause word as a clause. PostgreSQL reads a word after a dot, or after `AS` in a select list, as a name. `SELECT * FROM public.order`, `o.group` and `AS from` now map to their table and columns, so the result can be edited and exported. Before, each was refused or fell back to a placeholder table; no wrong table was named in the cases checked.
- **Limits**: a keyword alias written without `AS` is still refused, and the cell editor still refuses `schema.table.column` in the select list.
- **Verification**:
  - Focused: a mapper test over nine keyword shapes and four real clauses.
  - Live PostgreSQL 18.7: `a_table_and_columns_named_by_keywords_can_be_edited_and_replayed` edits a cell and replays a generated `INSERT` through a table named `order` with swapped keyword labels.
  - Full suite (`cargo xtask verify`, pre-push hook, on `a692b091`): `3,467` tests passed, `0` failed, `0` ignored, including the real-PTY tests and plain and TLS PostgreSQL 18.7. Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Unverified: PostgreSQL 14-17, MSRV 1.90, Windows and Linux (hosted CI), and use in a real terminal.

## Quoted object names and REINDEX DATABASE - 21 December 2026

- **Quoted names**: `maintain`, `ddl`, `run-routine` and `profile-routine` split a typed name at the first dot and ignored quotes. `"my.schema".t` could not be reached, and `ddl` and the routine commands rejected every quoted name. They now share `parse_object_name` in `src/query/identifiers.rs`. A malformed quoted name or an empty part is refused with exit `2` before connecting. Names typed without quotes mean what they did before.
- **`maintain reindex --database`** always failed: it sent `REINDEX DATABASE current_database();`, which is a syntax error. The session now asks the server for the database name and quotes it. PostgreSQL 14 and 15 require the name; it is optional from 16 (PostgreSQL documentation, checked 21 December 2026).
- **Limits**: `partition plan` and `browse` keep their own name parsers (both read quoted names correctly, checked on PostgreSQL 18.7), and a typed `COPY` source containing a dot is still passed through as typed.
- **Verification**:
  - Live PostgreSQL 18.7: the old and new binaries were run side by side on names holding dots. The old one failed on every quoted form and the new one reached the right object. New tests in `tests/cli_contract.rs` cover this, the refusals, and a rebuilt index after `reindex --database --concurrently` in a scratch database. The plain form was run by hand only.
  - Full suite (`cargo xtask verify`, pre-push hook, on `f56c033d`): `3,471` tests passed, `0` failed, `0` ignored, including the real-PTY tests and plain and TLS PostgreSQL 18.7. Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo xtask security`): `4` gates passed. `actionlint` failed on `.github/workflows/release.yml`, as on 19 December; this change does not touch it. `zizmor`, `gitleaks` and `cargo-deny` were skipped.
  - Toolchain: Homebrew `rustc` 1.100.1, not the pinned 1.97.1.
  - Unverified: PostgreSQL 14-17, MSRV 1.90, Windows and Linux builds (hosted CI), and the maintenance overlay in a real terminal.

## TLS key exchange group shown on the connection report - 19 December 2026

The connection details, the plain connection summary and the `connect --check` report now name the key exchange group a session negotiated, for example `TLS TLSv1.3 verify-full X25519MLKEM768`, and call it post-quantum only when that group was read back and is one. Otherwise they say it was not read back.

- **Route**: rustls hands the group the server chose to the configuration's session store once a TLS 1.3 handshake has verified the server's Finished message. `src/postgres/tls.rs` keeps it there (`KeyExchangeObserver`) and clears it at the start of each connection attempt (`ObservedConnector`). No new crate, no `unsafe`, no leaked allocations, connector unchanged. Why not the other routes is in ADR-0004, "Showing the negotiated group".
- **Limits**: TLS 1.2 sessions show the group as not read back. The group is dropped unless `pg_stat_ssl` reports `TLSv1.3`. Behind a proxy that ends TLS it is the client-to-proxy leg. Resumption is off and no hint is returned, so every attempt offers the hybrid share. `plan_history` now binds on `TlsState::protection_label()`, which has no group, so existing series stay valid and a server changing `ssl_groups` does not break them.
- **Verification**:
  - Focused: `postgres::tls` unit tests (`22 passed`) and the rendered connection details test in `ui::layout`. `tests/tls_key_exchange_group.rs` (`4 passed`, none skipped here) runs real handshakes in memory against a rustls server using the fixture certificate: hybrid chosen, classical chosen, a hello retry request, and TLS 1.2. Each compares the observer with rustls's own answer for the same connection. It skips wherever `docker/tls/generated` has no certificate, and a skip proves nothing.
  - Live PostgreSQL 18.7 (TLS fixture): `a_server_that_offers_the_hybrid_group_negotiates_it` passed five times, the last after the final edit. A session opened before `ssl_groups` is set reports `X25519` and matches the probe handshake. After the reload a new session reports `X25519MLKEM768`. With `ssl_max_protocol_version = 'TLSv1.2'` a new session reports TLSv1.2 and no group. The test resets both settings first and always restores them. The nine other TLS integration tests and the notice, retained result, plan history, fleet and bench session contracts passed against the same fixtures.
  - Full suite (`cargo --locked xtask verify`): formatting, lints, API documentation and doctests pass. Workspace tests: `3,401` passed, `63` failed. All 63 are real-PTY tests that need `openpty`, which this sandbox refuses (`openpty: Operation not permitted`); they are not evidence either way. The database-backed and Unix socket gates were skipped by xtask (no Docker daemon from the sandbox), so the live results above were run by hand against the fixtures already listening on 55432 and 55433.
  - Security (`cargo --locked xtask security`): `4` gates passed (policy and supply-chain contracts, `AGENTS.md` equals `CLAUDE.md`, sidecar unit tests, governed prose dashes). `actionlint` failed on shellcheck SC2337 in `.github/workflows/release.yml`, which this change does not touch. `zizmor`, `gitleaks` and `cargo-deny` were skipped (no Docker daemon, tools not on PATH).
  - Toolchain: Homebrew `rustc` and `cargo` 1.100.1, because the `cargo` launcher's SSD check cannot run in the sandbox. `rust-toolchain.toml` pins 1.97.1, which was not used.
  - Unverified: the 63 PTY tests, the pinned 1.97.1 toolchain, MSRV 1.90, the Windows and Linux builds, PostgreSQL 14-17 (hosted CI), a TLS-terminating proxy, and the connection details in a real terminal.

## Post-quantum TLS key exchange - 19 December 2026

The client now offers the hybrid `X25519MLKEM768` group first on TLS 1.3. The provider moved from `ring` to `aws-lc-rs` (ADR-0004, amended).

- **What it gives**: protection of recorded sessions against later decryption, when the server offers the group. Certificates and signatures stay classical.
- **PostgreSQL does not offer it by default**: the fixture's `ssl_groups` is `X25519:prime256v1`. It needs PostgreSQL 18 built against OpenSSL 3.5 or later and `ssl_groups` naming the group.
- **Not done**: there is no switch to turn the group off; third-party notices for AWS-LC (OpenSSL-derived code) are an owner release decision. The negotiated group is shown by the entry above.
- **Verification**:
  - Focused: `postgres::tls` unit tests pin the first preference, keep classical groups available, and read the hybrid key share out of the ClientHello for every TLS mode.
  - Live: one test sets `ssl_groups` on the PostgreSQL 18.7 TLS fixture (OpenSSL 3.5.9), completes a real handshake, reads the negotiated group back and restores the setting. It skips below PostgreSQL 18, where the group cannot be configured.
  - Unverified: Windows and macOS builds of the release workflow, PostgreSQL 14-17 (hosted CI shows only that they still connect), and servers behind a middlebox that mishandles a 1.5 KB ClientHello.

## Security: legacy string literals, write classification and identifier quoting - 17 December 2026

Three defects found while reviewing the M117-M121 audit fixes. All predate M117.

- **Injection through stored data with `standard_conforming_strings = off`.** Client-built literals holding a backslash are now written as `E'...'`, so a stored value cannot close its own literal. Confirmed live before the fix: a stored key emptied a temporary table through the data browser.
- **Writes read as reads with the setting off.** SQL is now also read the legacy way, and the more dangerous reading wins.
- **Unquoted names (any setting).** `NOTIFY`, `LISTEN`, `COPY`, maintenance, routine, mask, seed, sync and partition paths now quote identifiers through one helper.
- **Limits**: a maintenance target such as `"my.schema".t` still splits at the first dot and fails (addressed by the 21 December entry above); a typed `COPY` source containing a dot is passed through as typed; the data browser can refuse a backslash filter with a multi-column page cursor even with the setting on.
- **Verification**:
  - Live PostgreSQL 18.7: hostile values and names on temporary tables, with the setting on and off.
  - Full suite (`cargo --locked xtask verify`): `3,443` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI).

## Results Grid exports: upsert, typed VALUES CTE and CREATE TABLE, plus rounded-float guards (`172`, M126) - 17 December 2026

Milestone M126 (`172`) adds three opt-in clipboard exports: `copy-table-upsert-sql`, `copy-table-typed-values-cte` and `copy-table-create-table-sql`. Exports that name a real table's columns go through the source-column mapper.

- **Data-loss guards**: when `extra_float_digits` is set below 1, float cells are rounded text. The upsert export, keyed row drafts, data browser review drafts and the reviewed cell update now refuse rather than write rounded values or match a row by a rounded key. Only the upsert export is new in this milestone; the other paths predate it.
- **Limits**: the refusal tracks the app's own session control, so a typed `SET extra_float_digits` gets past it. INSERT and COPY exports and copied `WHERE` predicates still carry rounded text. User-defined float ranges, composites and extension types are not recognised. Exported values are the session's text output, so `DateStyle` and `IntervalStyle` affect how they read back.
- **Verification**:
  - Live PostgreSQL 18.7: `results_table_upsert_typed_values_cte_and_create_table_exports_work_against_live_postgresql` passed.
  - Full suite (`cargo --locked xtask verify`): `3,407` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI), and use in a real terminal.

## Object Tree quick SQL: sample, column indexes, visibility map and day buckets (`171`, M125) - 17 December 2026

Milestone M125 (`171`) adds four non-executing Object Tree builders: `object-select-sample`, `object-column-indexes`, `object-table-visibility-map` and `object-column-time-buckets`.

- **Implementation**: builders in `src/query/object_sql.rs`, wired through actions, keymap, discovery and the reducer. Time buckets leave out `infinity` values and bucket `date` columns on the date itself. The visibility map query is refused for partitioned tables.
- **Limits**: visibility map figures are stored estimates, only as fresh as the last vacuum or analyze. The time bucket query reads the whole table.
- **Verification**:
  - Live PostgreSQL 18.7: `object_select_sample_column_indexes_visibility_map_and_time_buckets_execute_against_live_postgresql` passed.
  - Full suite (`cargo --locked xtask verify`): `3,384` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI), and use in a real terminal.

## Query Plan diagnostic jumps: heap fetches, lossy bitmap, worker shortfall and never executed (`170`, M124) - 17 December 2026

Milestone M124 (`170`) adds four local jumps over a retained query plan: `plan-jump-heap-fetches`, `plan-jump-lossy-bitmap`, `plan-jump-worker-shortfall` and `plan-jump-never-executed`.

- **Implementation**: predicates and path lists in `src/query/plan.rs`, view jumps in `src/app/plan.rs`, wired through actions, keymap, discovery and the reducer. The lossy jump also counts blocks reported per parallel worker.
- **Limits**: each jump reports only what the plan JSON carries, and the empty notices say so. These fields need `EXPLAIN ANALYZE`. A Gather run more than once reports only its last execution, and a truncated plan is searched only across its retained nodes.
- **Verification**:
  - Live PostgreSQL 18.7: `plan_heap_fetches_lossy_bitmap_worker_shortfall_and_never_executed_jumps_work_against_live_postgresql` passed.
  - Full suite (`cargo --locked xtask verify`): `3,375` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI), and use in a real terminal.

## Session settings refused inside transactions, plus DateStyle, maintenance worker, IO and vacuum delay controls (`169`, M123) - 17 December 2026

Milestone M123 (`169`) closes a stale-value defect and adds four session controls: `set-datestyle-order`, `set-parallel-maintenance-workers`, `set-effective-io-concurrency` and `set-vacuum-cost-delay`.

- **Behaviour change (owner decision)**: every session control is now refused while a transaction is open, failed or unknown. PostgreSQL reverts such a change on `ROLLBACK` or `ROLLBACK TO SAVEPOINT` while Connection details kept showing it. Use `SET LOCAL` in the editor for a transaction-scoped value.
- **Also fixed**: a newly opened session is treated as autocommit, so the controls work immediately after connecting, switching or reconnecting. `vacuum_cost_delay` is sent unrounded.
- **Limits**: `DateStyle` changes input order only and keeps ISO output. A value changed by typed `SET`, `RESET ALL` or `DISCARD ALL` is still not observed. A setting still in flight does not count as busy, so a `BEGIN` sent immediately after it could in principle overtake it. Other cost settings still round to four decimals. No further user-settable settings are left to add on PostgreSQL 14-18 without version gating.
- **Verification**:
  - Full suite (`cargo --locked xtask verify`): `3,369` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI), `effective_io_concurrency` on a server without `posix_fadvise`, and use in a real terminal.

## Statement CONCURRENTLY, NOT VALID, IF EXISTS & IF NOT EXISTS Toggles (`168`, M122) - 17 December 2026

Milestone M122 (`168`) adds four single-statement DDL safety toggles: `toggle-statement-concurrently`, `toggle-statement-not-valid`, `toggle-statement-if-exists` and `toggle-statement-if-not-exists`. Each is one undoable editor edit and nothing is executed.

- **Implementation**: Added the four builders in `src/query/statement_ops.rs` on the existing depth-zero scanner and wired `Action::{ToggleStatementConcurrently, ToggleStatementNotValid, ToggleStatementIfExists, ToggleStatementIfNotExists}` across `message.rs`, `ui/keymap.rs`, `discovery.rs` and `update.rs`. A statement shape that is not clearly supported is refused. Removing `CONCURRENTLY` says what the plain form blocks, and removing `NOT VALID` says existing rows are checked.
- **Limits**: These are text edits. They do not know the session's transaction state, whether a table is partitioned, or whether a materialized view has the unique index that a concurrent refresh needs.
- **Verification**:
  - Focused: `query::statement_ops::tests` (`38 passed`).
  - Live PostgreSQL 18.7: `statement_concurrently_not_valid_if_exists_and_if_not_exists_toggles_execute_against_live_postgresql` passed. The `CONCURRENTLY` step ran on a temporary table, so it shows the syntax is accepted and nothing about concurrent behaviour.
  - Full suite (`cargo --locked xtask verify`): `3,353` tests passed, `0` failed, `0` ignored; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed; `cargo-deny` skipped (not on PATH).
  - Unverified locally: PostgreSQL 14-17 (hosted CI), and palette use in a real terminal.

## Post-M121 audit fixes: export column mapping, query wraps, and lexer agreement with PostgreSQL - 17 December 2026

An independent review of M117-M121 and two pre-merge reviews of the fixes found defects that the milestones' own tests had passed. Fixed on `fix/m117-m121-audit-findings`:

- **Wrong columns in generated SQL.** COPY, INSERT, and keyed UPDATE, DELETE and upsert drafts named a table's columns after result aliases. With one source relation they now map through the source projection and refuse when a column cannot be mapped; joins, CTEs and queries without `FROM` still draft with the `"table_name"` placeholder and result labels. A single-table query with a computed column, which used to draft with the placeholder, is now refused.
- **Column NULL profile.** It now keeps duplicate column names and column order (`json_each(to_json(...)) WITH ORDINALITY`), and labels its count `null_or_json_null_count` because JSON `null` and SQL `NULL` are not distinguished. A query with no rows returns no profile rows.
- **Read-only query wraps** refuse a data-modifying `WITH`. `PREPARE` and the `EXPLAIN` wraps still accept one.
- **Lexer and write classification.** Plain strings ending in `e` + quote (for example `name'...'`) are no longer read as escape strings, `--` comments end at carriage return as well as line feed, and a column named `sub` no longer captures six query wraps. Several of these predate M117 and could make a statement that writes be classified as a read.

Verification on the committed source tree:

- Full suite (`cargo --locked xtask verify`): `3,345` tests passed, `0` failed, `0` ignored, across formatting, lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL 18.7; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
- Security (`cargo --locked xtask security`): `7/8` gates passed; `1` skipped (`cargo-deny` not on PATH).
- Live behaviour was checked locally on PostgreSQL 18.7 only; PostgreSQL 14-17 rest on hosted CI.

Known gaps left open:

- The `standard_conforming_strings = off` disagreement noted here is addressed by the security entry above. Classification stays advisory; database privileges remain the control.
- Row-lock and set-operation toggles accepted a statement whose CTE body modifies data; fixed on 21 December 2026 (above).
- An unquoted keyword alias such as `AS group` makes column mapping refuse (addressed by the 21 December entry on keyword names).
- A session setting applied inside a transaction could still show after `ROLLBACK`; M123 (above) now refuses such changes.
- Existing table exports report every builder refusal as "too large" (addressed by the 21 December entry on copy refusals).
- The editor line-comment toggle still treats only line feed as a line break.
- The live COPY test replays the data rows but checks the column header as text.

## Results Cell Case-Insensitive Prefix & Suffix ILIKE and COPY FROM STDIN Export (`167`, M121) - 17 December 2026

Milestone M121 (`167`) adds case-insensitive prefix (`insert-cell-iprefix-clause`) and suffix (`insert-cell-isuffix-clause`) cell `ILIKE` predicate drafts, opt-in OSC 52 single-row `COPY ... FROM STDIN;` text-format export (`copy-row-copy-stdin`), and bounded multi-row `COPY ... FROM STDIN;` text-format export (`copy-table-copy-stdin`).

- **Implementation**: Added `build_cell_iprefix_clause`, `build_cell_isuffix_clause`, `escape_copy_text_field`, `render_copy_stdin_rows`, `build_row_copy_stdin`, and `build_table_copy_stdin` in `src/query/copy_sql.rs` (`src/query/copy_sql/tests.rs`); wired `Action::{InsertCellIprefixClause, InsertCellIsuffixClause, CopyRowCopyStdin, CopyTableCopyStdin}`, `CopyKind::{RowCopyStdin, TableCopyStdin}`, `CellWherePredicate::{Iprefix, Isuffix}`, and shared target inference (`infer_copy_sql_source`) across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with hidden-column projection, PostgreSQL COPY text escaping (`\\`, `\t`, `\n`, `\r`, `\b`, `\f`, `\v`, `\N`, `\.`), and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::copy_sql::tests` (`27 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `results_cell_iprefix_isuffix_and_copy_stdin_draft_and_stage_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `results_cell_iprefix_isuffix_and_copy_stdin_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live case-insensitive `ILIKE` prefix (`"za"`) and suffix (`"ar"`) queries against `"ZAR"` in `public.orders` plus `COPY "public"."orders" ... FROM STDIN;` formatting (`JobId(10163)..=JobId(10165)`).
  - Full suite (`cargo --locked xtask verify`): `3,313` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Object Exclusion Constraints, Generated Columns, Partial Indexes & Column Prefix Distribution SQL (`166`, M120) - 17 December 2026

Milestone M120 (`166`) adds four non-executing Object Tree quick-SQL builders for PostgreSQL 14-18 schema and data quality audits: `EXCLUDE` constraints (`object-table-exclusion-constraints`), generated and identity columns (`object-table-generated-columns`), partial and expression indexes (`object-table-partial-indexes`), and 3-char column prefix frequency distribution (`object-column-prefix-distribution`).

- **Implementation**: Added `build_table_exclusion_constraints_sql`, `build_table_generated_columns_sql`, `build_table_partial_indexes_sql`, and `build_column_prefix_distribution_sql` in `src/query/object_sql.rs` (`src/query/object_sql/tests.rs`); wired `Action::{ObjectTableExclusionConstraints, ObjectTableGeneratedColumns, ObjectTablePartialIndexes, ObjectColumnPrefixDistribution}` and `ObjectQuickSqlKind::{TableExclusionConstraints, TableGeneratedColumns, TablePartialIndexes, ColumnPrefixDistribution}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with identifier/regclass escaping, 1 MiB bounds, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::object_sql::tests` (`33 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `object_exclusion_constraints_generated_columns_partial_indexes_and_column_prefix_distribution_draft_and_undo_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `object_exclusion_constraints_generated_columns_partial_indexes_and_column_prefix_distribution_execute_against_live_postgresql` passed (`1 passed; 0 failed`), executing all four audits against `public.orders` (`JobId(10159)..=JobId(10162)`) and verifying top prefix `"ZAR"` on `public.orders(currency)`.
  - Full suite (`cargo --locked xtask verify`): `3,310` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Query Plan Anti Join, Semi Join & Outer Join Jumps + Tree Copy (`165`, M119) - 17 December 2026

Milestone M119 (`165`) adds `Join Type` retention in `DISPLAY_FACTS`, local depth-first navigation across Anti Join (`plan-jump-anti-join`, matching `Anti` / `Right Anti`), Semi Join (`plan-jump-semi-join`, matching `Semi` / `Right Semi`), and Outer Join (`plan-jump-outer-join`, matching `Left` / `Right` / `Full`) nodes, and opt-in OSC 52 indented ASCII tree export (`copy-plan-tree`).

- **Implementation**: Added `Join Type` to `DISPLAY_FACTS`, `PlanNode::{is_anti_join, is_semi_join, is_outer_join}`, `PlanDocument::{anti_join_paths, semi_join_paths, outer_join_paths, render_tree}`, `count_metrics` (`43`), and `node_flags` in `src/query/plan.rs`; added `PlanView::jump_to_next_{anti_join, semi_join, outer_join}` in `src/app/plan.rs`; wired `Action::{PlanJumpAntiJoin, PlanJumpSemiJoin, PlanJumpOuterJoin, CopyPlanTree}` and `CopyKind::PlanTree` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with strict 1 MiB bounds, control-character sanitization, and opt-in OSC 52 clipboard confirmation.
- **Verification**:
  - Focused: `query::plan::tests` (`23 passed`), `app::plan::tests` (`19 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `plan_anti_semi_outer_join_jumps_and_tree_copy_work_end_to_end` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `plan_anti_semi_outer_join_jumps_and_tree_copy_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live Anti Join (`NOT EXISTS` with `Join Type`), Semi Join (`EXISTS`), and Outer Join (`LEFT JOIN`) plans plus `render_tree` (`JobId(10156)..=JobId(10158)`).
  - Full suite (`cargo --locked xtask verify`): `3,307` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Live Session Client Messages, Quote Identifiers, Check Function Bodies & Row Security Controls (`164`, M118) - 17 December 2026

Milestone M118 (`164`) adds live PostgreSQL session `client_min_messages` (`set-client-min-messages`), `quote_all_identifiers` (`set-quote-all-identifiers`), `check_function_bodies` (`set-check-function-bodies`), and `row_security` (`set-row-security`) controls with enum/boolean validation, `RESET` semantics, palette prefill, conditional **Connection details** rows, and disconnect reset.

- **Implementation**: Added `SessionPlannerGuc::{ClientMinMessages, QuoteAllIdentifiers, CheckFunctionBodies, RowSecurity}` and `parse_client_min_messages_input` in `src/connection/target.rs` (re-exported via `src/connection/mod.rs`); wired `Action::{SetClientMinMessages, SetQuoteAllIdentifiers, SetCheckFunctionBodies, SetRowSecurity}`, `NamePrompt::for_planner_guc`, disconnect cleanup, conditional **Connection details** rows (`Client msgs`, `Quote idents`, `Check fn bodies`, `Row security`), and `(96, 92)` modal height across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs`.
- **Verification**:
  - Focused: `connection::target::tests` (`50 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::layout::tests` (`150 passed`), `session_client_min_messages_quote_idents_check_fn_bodies_and_row_security_round_trip_and_clear_on_disconnect` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `session_client_min_messages_quote_idents_check_fn_bodies_and_row_security_controls_work_against_live_postgresql` passed (`1 passed; 0 failed`), round-tripping and resetting all four USERSET GUCs and rejecting invalid inputs via `DiagnosticKind::Usage`.
  - Full suite (`cargo --locked xtask verify`): `3,303` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Statement EXPLAIN Buffers, Column NULL Profile, INTERSECT ALL & EXCEPT ALL (`163`, M117) - 17 December 2026

Milestone M117 (`163`) adds single-statement offline `EXPLAIN (BUFFERS)` wrapping (`wrap-statement-in-explain-buffers`), per-column `NULL` profile wrapping (SQL since corrected, see the audit fixes above) (`wrap-statement-in-column-nulls`), top-level `INTERSECT` / `INTERSECT ALL` toggling (`toggle-statement-intersect-all`), and top-level `EXCEPT` / `EXCEPT ALL` toggling (`toggle-statement-except-all`).

- **Implementation**: Added `StatementOpError::{NotWrappableInExplainBuffers, NotWrappableInColumnNulls, NotIntersectAllToggleable, ComplexIntersectClause, NotExceptAllToggleable, ComplexExceptClause}`, `WrapKind::{ExplainBuffers, ColumnNulls}`, `wrap_statement_in_explain_buffers_at`, `wrap_statement_in_column_nulls_at`, and generalized `toggle_set_op_all_at` powering `toggle_statement_union_all_at`, `toggle_statement_intersect_all_at`, and `toggle_statement_except_all_at` in `src/query/statement_ops.rs` (`src/query/statement_ops/tests.rs`); wired `Action::{WrapStatementInExplainBuffers, WrapStatementInColumnNulls, ToggleStatementIntersectAll, ToggleStatementExceptAll}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with atomic single-undo editor mutation and zero automatic execution.
- **Verification**:
  - Focused: `query::statement_ops::tests` (`25 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `statement_explain_buffers_column_nulls_intersect_all_and_except_all_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `statement_explain_buffers_column_nulls_intersect_all_and_except_all_ops_execute_against_live_postgresql` passed (`1 passed; 0 failed`), verifying `EXPLAIN (BUFFERS)` on `public.orders`, per-column `NULL` profiling, and `INTERSECT` / `INTERSECT ALL` plus `EXCEPT` / `EXCEPT ALL` row-multiplicity changes across PG 18.7 (`JobId(10150)..=JobId(10155)`).
  - Full suite (`cargo --locked xtask verify`): `3,300` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Results Cell Prefix & Suffix LIKE and psql Expanded Export (`162`, M116) - 16 December 2026

Milestone M116 (`162`) adds case-sensitive prefix (`insert-cell-prefix-clause`) and suffix (`insert-cell-suffix-clause`) cell `LIKE` predicate drafts, opt-in OSC 52 single-row `psql \x` expanded export (`copy-row-psql-expanded`), and bounded multi-row `psql \x` expanded export (`copy-table-psql-expanded`).

- **Implementation**: Generalized `build_cell_pattern_predicate` and added `build_cell_prefix_clause`, `build_cell_suffix_clause`, `render_psql_expanded_rows`, `build_row_psql_expanded`, and `build_table_psql_expanded` in `src/query/copy_sql.rs`; wired `Action::{InsertCellPrefixClause, InsertCellSuffixClause, CopyRowPsqlExpanded, CopyTablePsqlExpanded}`, `CopyKind::{RowPsqlExpanded, TablePsqlExpanded}`, and `CellWherePredicate::{Prefix, Suffix}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with hidden-column projection, control-character sanitization, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::copy_sql::tests` (`26 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `results_cell_prefix_suffix_and_psql_expanded_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `results_cell_prefix_suffix_and_psql_expanded_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live case-sensitive prefix/suffix `LIKE` queries on `public.orders(currency)` and aligned `psql \x` `-[ RECORD i ]` output.
  - Full suite (`cargo --locked xtask verify`): `3,297` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Object Check Constraints, DML Activity, Column Collations & Column Top Lengths SQL (`161`, M115) - 16 December 2026

Milestone M115 (`161`) adds four non-executing Object Tree quick-SQL builders for PostgreSQL 14-18 schema and data quality audits: table `CHECK` constraints (`object-table-check-constraints`), insert/update/delete DML write shares & maintenance counters (`object-table-dml-activity`), per-column collation provider & determinism metadata (`object-table-column-collations`), and longest non-null column values by character and octet length (`object-column-top-lengths`).

- **Implementation**: Added `build_table_check_constraints_sql`, `build_table_dml_activity_sql`, `build_table_column_collations_sql`, and `build_column_top_lengths_sql` in `src/query/object_sql.rs`; wired `Action::{ObjectTableCheckConstraints, ObjectTableDmlActivity, ObjectTableColumnCollations, ObjectColumnTopLengths}` and `ObjectQuickSqlKind::{TableCheckConstraints, TableDmlActivity, TableColumnCollations, ColumnTopLengths}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with relation-kind gating, identifier/NUL validation, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::object_sql::tests` (`32 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `object_check_constraints_dml_activity_column_collations_and_column_top_lengths_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `object_check_constraints_dml_activity_column_collations_and_column_top_lengths_execute_against_live_postgresql` passed (`1 passed; 0 failed`), executing all four generated queries against `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,294` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Query Plan Index-Only Scan, Gather & Merge Append Jumps + ASCII Copy (`160`, M114) - 16 December 2026

Milestone M114 (`160`) extends structured PostgreSQL query plan navigation and export with depth-first jumps across `Index Only Scan` (`plan-jump-index-only-scan`, retaining `Heap Fetches`), `Gather` / `Gather Merge` (`plan-jump-gather`, retaining `Single Copy`), and `Merge Append` (`plan-jump-merge-append`) nodes plus sanitized, single-line-escaped, bounded fixed-width ASCII box table export (`copy-plan-ascii`).

- **Implementation**: Retained `Heap Fetches` and `Single Copy` in `DISPLAY_FACTS`, added `PlanNode::{is_index_only_scan, is_gather_node, is_merge_append_node}`, `PlanDocument::{index_only_scan_paths, gather_paths, merge_append_paths, render_ascii}`, `count_metrics` (`index_only_scans`, `gathers`, `merge_appends`), and `node_flags` (`index-only-scan`, `gather`, `merge-append`) in `src/query/plan.rs`; added `PlanView::jump_to_next_{index_only_scan, gather, merge_append}` in `src/app/plan.rs`; wired `Action::{PlanJumpIndexOnlyScan, PlanJumpGather, PlanJumpMergeAppend, CopyPlanAscii}` and `CopyKind::PlanAscii` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`.
- **Verification**:
  - Focused: `query::plan::tests` (`22 passed`), `app::plan::tests` (`18 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `plan_index_only_scan_gather_merge_append_jumps_and_ascii_copy_work_end_to_end` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `plan_index_only_scan_gather_merge_append_jumps_and_ascii_copy_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` plans for `Index Only Scan` (`Heap Fetches`), `Gather` (`Workers Planned`), and `Merge Append`, node jumps, and fixed-width ASCII box export.
  - Full suite (`cargo --locked xtask verify`): `3,291` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Live Session Synchronous Commit, Bytea Output, IntervalStyle & Extra Float Digits Controls (`159`, M113) - 16 December 2026

Milestone M113 (`159`) extends live PostgreSQL session controls in `src/connection/target.rs` with `synchronous_commit` (`set-synchronous-commit`, `on`/`off`/`local`/`remote_write`/`remote_apply`), `bytea_output` (`set-bytea-output`, `hex`/`escape`), `IntervalStyle` (`set-intervalstyle`, `postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`), and `extra_float_digits` (`set-extra-float-digits`, `-15..=3`) across bounds/enum parsing, palette prefill, conditional **Connection details** rows, disconnect cleanup, and live PostgreSQL round-trip verification.

- **Implementation**: Added `MIN_EXTRA_FLOAT_DIGITS`, `MAX_EXTRA_FLOAT_DIGITS`, `SessionPlannerGuc::{SynchronousCommit, ByteaOutput, IntervalStyle, ExtraFloatDigits}`, `parse_pg_int_guc_input`, and `parse_{synchronous_commit, bytea_output, intervalstyle, extra_float_digits}_input` in `src/connection/target.rs` (re-exported via `src/connection/mod.rs`); wired `Action::{SetSynchronousCommit, SetByteaOutput, SetIntervalStyle, SetExtraFloatDigits}` and `Model` state/hints across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with conditional **Connection details** rows (`Sync commit`, `Bytea output`, `Interval style`, `Float digits`), overlay height adjustment `(96, 86)`, and disconnect reset.
- **Verification**:
  - Focused: `connection::target::tests` (`49 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::layout::tests` (`150 passed`), `session_synchronous_commit_bytea_output_intervalstyle_and_extra_float_digits_controls_round_trip_and_clear_on_disconnect` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `session_synchronous_commit_bytea_output_intervalstyle_and_extra_float_digits_controls_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `set_planner_guc` round-trips, `RESET` cleanup, and `DiagnosticKind::Usage` refusal of out-of-range/invalid inputs.
  - Full suite (`cargo --locked xtask verify`): `3,287` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Statement EXPLAIN Summary, Settings, Verbose & SKIP LOCKED (`158`, M112) - 16 December 2026

Milestone M112 (`158`) adds four single-statement offline PostgreSQL 14-18 SQL transforms without automatic execution: `EXPLAIN (SUMMARY ON)` wrapping (`wrap-statement-in-explain-summary`), `EXPLAIN (SETTINGS ON)` wrapping (`wrap-statement-in-explain-settings`), `EXPLAIN (VERBOSE)` wrapping (`wrap-statement-in-explain-verbose`), and `SKIP LOCKED` row-lock modifier toggling (`toggle-statement-skip-locked`).

- **Implementation**: Added `StatementOpError::{NotWrappableInExplainSummary, NotWrappableInExplainSettings, NotWrappableInExplainVerbose, NotSkipLockedToggleable}`, `WrapKind::{ExplainSummary, ExplainSettings, ExplainVerbose}`, `wrap_statement_in_explain_summary_at`, `wrap_statement_in_explain_settings_at`, `wrap_statement_in_explain_verbose_at`, and `toggle_statement_skip_locked_at` (sharing `toggle_row_lock_suffix_at` with `toggle_statement_nowait_at`) in `src/query/statement_ops.rs`; wired `Action::{WrapStatementInExplainSummary, WrapStatementInExplainSettings, WrapStatementInExplainVerbose, ToggleStatementSkipLocked}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with depth-0 lexer validation, refusal of `NOWAIT`, `OF table`, or comment-split `SKIP LOCKED`, `MAX_STATEMENT_OP_BYTES` bounds, and atomic single-undo editor edits.
- **Verification**:
  - Focused: `query::statement_ops::tests` (`24 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `statement_explain_summary_settings_verbose_and_skip_locked_ops_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `statement_explain_summary_settings_verbose_and_skip_locked_ops_execute_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `EXPLAIN (SUMMARY ON)` (`Planning Time:`), `EXPLAIN (SETTINGS ON)`, `EXPLAIN (VERBOSE)` (`Output:`), and `FOR SHARE` / `FOR SHARE SKIP LOCKED` round-trip execution on `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,284` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Results Cell LIKE and NOT LIKE, Row ASCII Box & Table psql Export (`157`, M111) - 16 December 2026

Milestone M111 (`157`) adds case-sensitive `LIKE` (`insert-cell-like-clause`) and `NOT LIKE` (`insert-cell-not-like-clause`) cell predicate drafts, opt-in OSC 52 single-row vertical 2-column ASCII box export (`copy-row-ascii`), and bounded classic PostgreSQL `psql` aligned table export (`copy-table-psql`).

- **Implementation**: Generalized `build_cell_pattern_predicate` and added `build_cell_like_clause`, `build_cell_not_like_clause`, `build_row_ascii`, and `build_table_psql` in `src/query/copy_sql.rs`; wired `Action::{InsertCellLikeClause, InsertCellNotLikeClause, CopyRowAscii, CopyTablePsql}`, `CopyKind::{RowAscii, TablePsql}`, and `CellWherePredicate::{Like, NotLike}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with hidden-column projection, control-character sanitization, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::copy_sql::tests` (`25 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `results_cell_like_not_like_row_ascii_and_table_psql_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `results_cell_like_not_like_row_ascii_and_table_psql_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live case-sensitive `LIKE` / `NOT LIKE` queries on `public.orders(currency)`, vertical ASCII row formatting, and aligned `psql` `(3 rows)` output with `NULL` preserved.
  - Full suite (`cargo --locked xtask verify`): `3,281` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Object Tree Not-Valid Constraints, Disabled Triggers, Seq vs Idx Scans & Column Rare Values SQL (`156`, M110) - 16 December 2026

Milestone M110 (`156`) adds four non-executing Object Tree quick-SQL builders for PostgreSQL 14-18 catalog and data quality audits: `NOT VALID` table constraints (`object-table-not-valid-constraints`), disabled/replica/always triggers (`object-table-disabled-triggers`), sequential vs index scan ratio (`object-table-seq-vs-idx-scans`), and least-frequent column values (`object-column-rare-values`).

- **Implementation**: Added `build_table_not_valid_constraints_sql`, `build_table_disabled_triggers_sql`, `build_table_seq_vs_idx_scans_sql`, and `build_column_rare_values_sql` in `src/query/object_sql.rs`; wired `Action::{ObjectTableNotValidConstraints, ObjectTableDisabledTriggers, ObjectTableSeqVsIdxScans, ObjectColumnRareValues}` and `ObjectQuickSqlKind::{TableNotValidConstraints, TableDisabledTriggers, TableSeqVsIdxScans, ColumnRareValues}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with relation-kind gating, identifier/NUL validation, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::object_sql::tests` (`31 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `object_not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `object_not_valid_constraints_disabled_triggers_seq_vs_idx_scans_and_column_rare_values_execute_against_live_postgresql` passed (`1 passed; 0 failed`), executing all four generated queries against `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,278` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Query Plan Memoize, Incremental Sort & SubPlan Jumps + HTML Copy (`155`, M109) - 16 December 2026

Milestone M109 (`155`) extends structured PostgreSQL query plan navigation and export with depth-first jumps across `Memoize` (`plan-jump-memoize`, retaining `Cache Overflows`), `Incremental Sort` (`plan-jump-incremental-sort`, retaining `Presorted Key`), and correlated `SubPlan` / uncorrelated `InitPlan` (`plan-jump-subplan`, excluding `CTE` definitions) nodes plus sanitized, HTML-entity-escaped, bounded `<table>` document export (`copy-plan-html`).

- **Implementation**: Retained `Cache Overflows` and `Presorted Key` in `DISPLAY_FACTS`, added `PlanNode::{is_memoize_node, is_incremental_sort_node, is_subplan_node}`, `PlanDocument::{memoize_paths, incremental_sort_paths, subplan_paths, count_metrics, render_html}`, Markdown/JSON summary counts (`memoize_nodes`, `incremental_sorts`, `subplans`), and `node_flags` (`memoize`, `incremental-sort`, `subplan`) in `src/query/plan.rs`; added `PlanView::jump_to_next_{memoize, incremental_sort, subplan}` in `src/app/plan.rs`; wired `Action::{PlanJumpMemoize, PlanJumpIncrementalSort, PlanJumpSubplan, CopyPlanHtml}` and `CopyKind::PlanHtml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`.
- **Verification**:
  - Focused: `query::plan::tests` (`21 passed`), `app::plan::tests` (`17 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `plan_memoize_incremental_sort_subplan_jumps_and_html_copy_work_end_to_end` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `plan_memoize_incremental_sort_subplan_jumps_and_html_copy_work_against_live_postgresql` passed (`1 passed; 0 failed`), executing live `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` plans for `Memoize` (`pg_class JOIN pg_namespace`), `Incremental Sort` (`pg_class ORDER BY oid, relname`, verifying `Presorted Key`), and `SubPlan`, verifying jumps and HTML `<table>` / `</table>` export.
  - Full suite (`cargo --locked xtask verify`): `3,275` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Live Session JIT Expressions, Tuple Deforming, GEQO Selection Bias & Seed Controls (`154`, M108) - 16 December 2026

Milestone M108 (`154`) extends live PostgreSQL session planner tuning with `jit_expressions` (`set-jit-expressions`, `on`/`off`), `jit_tuple_deforming` (`set-jit-tuple-deforming`, `on`/`off`), `geqo_selection_bias` (`set-geqo-selection-bias`, `1.5..=2.0`), and `geqo_seed` (`set-geqo-seed`, `0.0..=1.0`, normalizing `-0.0` to `"0"`) across bounds parsing, palette prefill, conditional **Connection details** rows, disconnect cleanup, and live PostgreSQL round-trip verification.

- **Implementation**: Added `SessionPlannerGuc::{JitExpressions, JitTupleDeforming, GeqoSelectionBias, GeqoSeed}`, bounds constants (`MIN_GEQO_SELECTION_BIAS`, `MAX_GEQO_SELECTION_BIAS`, `MIN_GEQO_SEED`, `MAX_GEQO_SEED`), `parse_geqo_selection_bias_input`, and `parse_geqo_seed_input` in `src/connection/target.rs` (re-exported via `src/connection/mod.rs`); wired `Action::{SetJitExpressions, SetJitTupleDeforming, SetGeqoSelectionBias, SetGeqoSeed}` and `Model` state/hints across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with conditional **Connection details** rows (`JIT exprs`, `JIT deform`, `GEQO bias`, `GEQO seed`) and disconnect cleanup.
- **Verification**:
  - Focused: `connection::target::tests` (`48 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::layout::tests` (`150 passed`), `session_jit_expressions_tuple_deforming_geqo_selection_bias_and_seed_controls_round_trip_and_clear_on_disconnect` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `session_jit_expressions_tuple_deforming_geqo_selection_bias_and_seed_controls_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `set_planner_guc` round-trips, `RESET` cleanup, and `DiagnosticKind::Usage` refusal of out-of-range inputs.
  - Full suite (`cargo --locked xtask verify`): `3,271` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Statement EXPLAIN YAML, No Timing, EXPLAIN XML & NOWAIT (`153`, M107) - 16 December 2026

Milestone M107 (`153`) adds four single-statement offline SQL transforms without automatic execution: `EXPLAIN (FORMAT YAML)` wrapping (`wrap-statement-in-explain-yaml`), `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` wrapping (`wrap-statement-in-explain-no-timing`), `EXPLAIN (FORMAT XML)` wrapping (`wrap-statement-in-explain-xml`), and `NOWAIT` row-lock modifier toggling (`toggle-statement-nowait`).

- **Implementation**: Added `StatementOpError::{NotWrappableInExplainYaml, NotWrappableInExplainNoTiming, NotWrappableInExplainXml, NotNowaitToggleable}`, `WrapKind::{ExplainYaml, ExplainNoTiming, ExplainXml}`, `wrap_statement_in_explain_yaml_at`, `wrap_statement_in_explain_no_timing_at`, `wrap_statement_in_explain_xml_at`, and `toggle_statement_nowait_at` in `src/query/statement_ops.rs`; wired `Action::{WrapStatementInExplainYaml, WrapStatementInExplainNoTiming, WrapStatementInExplainXml, ToggleStatementNowait}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with depth-0 lexer scanning across `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY SHARE`, refusal of `SKIP LOCKED`, `OF table`, or comment-split `NOWAIT`, `MAX_STATEMENT_OP_BYTES` bounds, and atomic single-undo editor edits.
- **Verification**:
  - Focused: `query::statement_ops::tests` (`23 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `statement_explain_yaml_no_timing_explain_xml_and_nowait_ops_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `statement_explain_yaml_no_timing_explain_xml_and_nowait_ops_execute_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `EXPLAIN (FORMAT YAML)`, `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` omitting `actual time=`, `EXPLAIN (FORMAT XML)`, and `FOR SHARE` / `FOR SHARE NOWAIT` round-trip execution on `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,268` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Results Cell > and <, Row SQL VALUES & Table ASCII Box (`152`, M106) - 16 December 2026

Milestone M106 (`152`) adds strict non-NULL cell `WHERE "col" > ...` (`insert-cell-gt-clause`) and `WHERE "col" < ...` (`insert-cell-lt-clause`) editor predicates, opt-in OSC 52 single-row escaped SQL `VALUES (...)` tuple export (`copy-row-sql-values`), and bounded plain ASCII `+---+` box table export (`copy-table-ascii`).

- **Implementation**: Extended `CellComparisonOp` with `GreaterThan` / `LessThan` and exported `build_cell_gt_clause`, `build_cell_lt_clause`, `build_row_sql_values` (sharing `append_sql_values_tuple` with `build_table_sql_values`), and `build_table_ascii` (sanitizing control characters via `sanitize_ascii_cell`) in `src/query/copy_sql.rs`; wired `Action::{InsertCellGtClause, InsertCellLtClause, CopyRowSqlValues, CopyTableAscii}` and `CopyKind::{RowSqlValues, TableAscii}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` (including `CellWherePredicate::{GreaterThan, LessThan}` and atomic single-undo editor insertion).
- **Verification**:
  - Focused: `query::copy_sql::tests` (`24 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `results_cell_gt_lt_row_sql_values_and_table_ascii_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `results_cell_gt_lt_row_sql_values_and_table_ascii_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `>` / `<` queries on `public.orders`, NULL rejection, SQL `VALUES (...)` round-tripping with `NULL`, and ASCII box formatting.
  - Full suite (`cargo --locked xtask verify`): `3,265` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Object Tree Invalid Indexes, HOT Updates, Column Storage & Column Non-ASCII SQL (`151`, M105) - 16 December 2026

Milestone M105 (`151`) adds four non-executing Object Tree quick-SQL builders for PostgreSQL invalid/unready/dead index detection (`object-table-invalid-indexes`), HOT update ratio and `reloptions` inspection (`object-table-hot-updates`), per-column TOAST storage/compression/alignment audit (`object-table-column-storage`), and column non-ASCII / control-character audit (`object-column-non-ascii`).

- **Implementation**: Added `build_table_invalid_indexes_sql`, `build_table_hot_updates_sql`, `build_table_column_storage_sql`, and `build_column_non_ascii_sql` in `src/query/object_sql.rs`; wired `Action::{ObjectTableInvalidIndexes, ObjectTableHotUpdates, ObjectTableColumnStorage, ObjectColumnNonAscii}` and `ObjectQuickSqlKind::{TableInvalidIndexes, TableHotUpdates, TableColumnStorage, ColumnNonAscii}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with relation-kind gating, identifier/NUL validation, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::object_sql::tests` (`30 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `object_invalid_indexes_hot_updates_column_storage_and_column_non_ascii_sql_execute_against_live_postgresql` passed (`1 passed; 0 failed`), executing all four generated queries against `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,262` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Query Plan Sample Scan, Table Function Scan & Group Jumps + XML Copy (`150`, M104) - 16 December 2026

Milestone M104 (`150`) extends structured PostgreSQL query plan navigation and export with depth-first jumps across `Sample Scan` (`plan-jump-sample-scan`), `Table Function Scan` (`plan-jump-table-function`), and `Group` (`plan-jump-group`) nodes plus sanitized, entity-escaped, bounded XML document export (`copy-plan-xml`).

- **Implementation**: Retained `Sampling Method` and `Table Function Name` in `DISPLAY_FACTS`, added `PlanNode::{is_sample_scan_node, is_table_function_scan, is_group_node}`, `PlanDocument::{sample_scan_paths, table_function_scan_paths, group_node_paths, render_xml}`, Markdown/JSON summary counts (`sample_scans`, `table_functions`, `group_nodes`), and `node_flags` (`sample-scan`, `table-function`, `group`) in `src/query/plan.rs`; added `PlanView::jump_to_next_{sample_scan, table_function, group}` in `src/app/plan.rs`; wired `Action::{PlanJumpSampleScan, PlanJumpTableFunction, PlanJumpGroup, CopyPlanXml}` and `CopyKind::PlanXml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs`.
- **Verification**:
  - Focused: `query::plan::tests` (`20 passed`), `app::plan::tests` (`16 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `plan_sample_scan_table_function_group_jumps_and_xml_copy_work_end_to_end` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `plan_sample_scan_table_function_group_jumps_and_xml_copy_work_against_live_postgresql` passed (`1 passed; 0 failed`), executing live `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` plans for `Sample Scan` (`Sampling Method`), `Table Function Scan` (`xmltable`, `Table Function Name`), and `Group` (`enable_hashagg = off`), verifying jumps and `<plan>` / `</plan>` XML export.
  - Full suite (`cargo --locked xtask verify`): `3,259` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Live Session Min Parallel Scan Sizes, Cursor Fraction & GEQO Effort Controls (`149`, M103) - 16 December 2026

Milestone M103 (`149`) extends live PostgreSQL session planner tuning with `min_parallel_table_scan_size` (`set-min-parallel-table-scan-size`, `0` or `8kB..=64GB`), `min_parallel_index_scan_size` (`set-min-parallel-index-scan-size`, `0` or `8kB..=64GB`), `cursor_tuple_fraction` (`set-cursor-tuple-fraction`, `0.0..=1.0`), and `geqo_effort` (`set-geqo-effort`, `1..=10`) across bounds parsing, palette prefill, conditional **Connection details** rows, disconnect cleanup, and live PostgreSQL round-trip verification.

- **Implementation**: Added `SessionPlannerGuc::{MinParallelTableScanSize, MinParallelIndexScanSize, CursorTupleFraction, GeqoEffort}`, bounds constants, shared `parse_pg_zero_or_memory_guc_input`, and parsers in `src/connection/target.rs` (re-exported from `src/connection/mod.rs`); wired `Action::{SetMinParallelTableScanSize, SetMinParallelIndexScanSize, SetCursorTupleFraction, SetGeqoEffort}` and `Model` state/hints across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs`, and `update.rs` with conditional **Connection details** rows (`Min par table`, `Min par index`, `Cursor fraction`, `GEQO effort`) and disconnect cleanup.
- **Verification**:
  - Focused: `connection::target::tests` (`47 passed`), `ui::layout::tests` (`150 passed`), `app::discovery::tests` (`passed`), `ui::keymap::tests` (`passed`), `session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_round_trip_and_clear_on_disconnect` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `session_min_parallel_scan_sizes_cursor_fraction_and_geqo_effort_controls_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `SET`, `SHOW`, `RESET`, `-0.0` normalization, and `DiagnosticKind::Usage` refusal of invalid values.
  - Full suite (`cargo --locked xtask verify`): `3,255` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Statement EXPLAIN COSTS OFF, EXPLAIN WAL, First Row & UNION ALL Ops (`148`, M102) - 16 December 2026

Milestone M102 (`148`) adds four single-statement offline SQL transforms without automatic execution: `EXPLAIN (COSTS OFF)` (`wrap-statement-in-explain-costs-off`), `EXPLAIN (ANALYZE, BUFFERS, WAL)` (`wrap-statement-in-explain-wal`), first-row `SELECT * FROM (...) AS sub LIMIT 1` wrapping (`wrap-statement-in-first-row`), and top-level `UNION` / `UNION ALL` toggling (`toggle-statement-union-all`).

- **Implementation**: Extended `WrapKind` (`ExplainCostsOff`, `ExplainWal`, `FirstRow`) and added `wrap_statement_in_explain_costs_off_at`, `wrap_statement_in_explain_wal_at`, `wrap_statement_in_first_row_at`, and `toggle_statement_union_all_at` in `src/query/statement_ops.rs`; wired `Action::{WrapStatementInExplainCostsOff, WrapStatementInExplainWal, WrapStatementInFirstRow, ToggleStatementUnionAll}` and `StatementTransformKind` variants across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with depth-0 lexer scanning, refusal of `UNION DISTINCT`, mixed `UNION`/`UNION ALL`, or comment-split `UNION ALL`, `MAX_STATEMENT_OP_BYTES` bounds, and atomic single-undo editor edits.
- **Verification**:
  - Focused: `query::statement_ops::tests` (`22 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `statement_explain_costs_off_explain_wal_first_row_and_union_all_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `statement_explain_costs_off_explain_wal_first_row_and_union_all_ops_execute_against_live_postgresql` passed (`1 passed; 0 failed`), verifying `EXPLAIN (COSTS OFF)` omits `cost=`, `EXPLAIN (ANALYZE, BUFFERS, WAL)` reports `Execution Time:`, first-row wrapping returns 1 ordered row, and `UNION` / `UNION ALL` round-trips between 4 and 2 rows.
  - Full suite (`cargo --locked xtask verify`): `3,252` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Results Grid `>=` / `<=` Predicates, Row XML & Table XML (`147`, M101) - 16 December 2026

Milestone M101 (`147`) adds non-NULL cell lower/upper range predicate builders (`insert-cell-gte-clause`, `insert-cell-lte-clause`), single-row XML element export (`copy-row-xml`), and bounded XML `<table>` document export (`copy-table-xml`) over retained PostgreSQL results.

- **Implementation**: Extended `CellComparisonOp` with `build_cell_gte_clause` and `build_cell_lte_clause`, extracted shared `escape_markup` / `escape_xml` and `append_xml_row`, and added `build_row_xml` / `build_table_xml` in `src/query/copy_sql.rs`; wired `Action::{InsertCellGteClause, InsertCellLteClause, CopyRowXml, CopyTableXml}` and `CopyKind::{RowXml, TableXml}` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with NULL/NUL/1 MiB guards, hidden-column projection, and stale-job refusal.
- **Verification**:
  - Focused: `query::copy_sql::tests` (`23 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `results_cell_gte_lte_row_xml_and_table_xml_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `results_cell_gte_lte_row_xml_and_table_xml_work_against_live_postgresql` passed (`1 passed; 0 failed`), executing live `>=` / `<=` queries against `public.orders` and verifying `<row>` / `<table>` XML output with `null="true"/>`.
  - Full suite (`cargo --locked xtask verify`): `3,249` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Object Tree Freeze Age, Duplicate Indexes, Unindexed FKs & Column Empty vs NULL SQL (`146`, M100) - 16 December 2026

Milestone M100 (`146`) adds four non-executing Object Tree quick-SQL builders for PostgreSQL XID/multixact freeze age (`object-table-freeze-age`), exact and prefix-covered duplicate valid indexes (`object-table-duplicate-indexes`), unindexed outgoing foreign keys (`object-table-unindexed-fks`), and column NULL vs empty string vs whitespace breakdown (`object-column-empty-vs-null`).

- **Implementation**: Added `build_table_freeze_age_sql`, `build_table_duplicate_indexes_sql`, `build_table_unindexed_fks_sql`, and `build_column_empty_vs_null_sql` in `src/query/object_sql.rs`; wired `Action::{ObjectTableFreezeAge, ObjectTableDuplicateIndexes, ObjectTableUnindexedFks, ObjectColumnEmptyVsNull}` and `ObjectQuickSqlKind::{TableFreezeAge, TableDuplicateIndexes, TableUnindexedFks, ColumnEmptyVsNull}` across `message.rs`, `ui/keymap.rs`, `discovery.rs`, and `update.rs` with relation-kind gating, identifier/NUL validation, and atomic single-undo editor insertion.
- **Verification**:
  - Focused: `query::object_sql::tests` (`29 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `object_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_work_cleanly` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `object_freeze_age_duplicate_indexes_unindexed_fks_and_column_empty_vs_null_sql_execute_against_live_postgresql` passed (`1 passed; 0 failed`), executing all four generated queries against `public.orders`.
  - Full suite (`cargo --locked xtask verify`): `3,246` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Query Plan ProjectSet, Recursive Union & WorkTable Scan Jumps + TOML Copy (`145`, M99) - 16 December 2026

Milestone M99 (`145`) extends structured PostgreSQL query plan navigation and export with depth-first jumps across `ProjectSet` (`plan-jump-project-set`), `Recursive Union` (`plan-jump-recursive-union`), and `WorkTable Scan` (`plan-jump-worktable-scan`) nodes plus opt-in OSC 52 TOML 1.0 document export (`copy-plan-toml`).

- **Implementation**: Added `PlanNode::{is_project_set_node, is_recursive_union_node, is_worktable_scan_node}`, `PlanDocument::{project_set_node_paths, recursive_union_node_paths, worktable_scan_node_paths, render_toml}` (plus `project_sets`/`recursive_unions`/`worktable_scans` summary/JSON counts and node flags), and `PlanView::jump_to_next_{project_set,recursive_union,worktable_scan}` in `src/query/plan.rs` and `src/app/plan.rs`; wired `Action::{PlanJumpProjectSet, PlanJumpRecursiveUnion, PlanJumpWorkTableScan, CopyPlanToml}` and `CopyKind::PlanToml` across `message.rs`, `model.rs`, `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with bounded ANSI/control sanitization and stale-generation refusal.
- **Verification**:
  - Focused: `query::plan::tests` (`19 passed`), `app::plan::tests` (`15 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::review::tests` (`12 passed`), `plan_project_set_recursive_union_worktable_jumps_and_toml_copy_work_end_to_end` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `plan_project_set_recursive_union_worktable_jumps_and_toml_copy_work_against_live_postgresql` passed (`1 passed; 0 failed`), verifying live `ProjectSet` (`generate_series`), `Recursive Union`, and `WorkTable Scan` (`WITH RECURSIVE`) plans plus `toml::from_str` round-trips.
  - Full suite (`cargo --locked xtask verify`): `3,243` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Live Session CPU Index Tuple Cost, CPU Operator Cost, JIT Inline & JIT Optimize Cost Controls (`144`, M98) - 16 December 2026

Milestone M98 (`144`) extends live PostgreSQL session planner tuning with `cpu_index_tuple_cost` (`set-cpu-index-tuple-cost`), `cpu_operator_cost` (`set-cpu-operator-cost`), `jit_inline_above_cost` (`set-jit-inline-above-cost`), and `jit_optimize_above_cost` (`set-jit-optimize-above-cost`) across the planner GUC parser/validator layer, keymap/discovery/palette UI (plus conditional **Connection details** rows), disconnect cleanup, and live PostgreSQL testing.

- **Implementation**: Extended `SessionPlannerGuc` in `src/connection/target.rs` (re-exported in `src/connection/mod.rs`) with `CpuIndexTupleCost`, `CpuOperatorCost`, `JitInlineAboveCost`, and `JitOptimizeAboveCost`, finite bounds constants (`MIN_CPU_INDEX_TUPLE_COST..=MAX_CPU_INDEX_TUPLE_COST`, `MIN_CPU_OPERATOR_COST..=MAX_CPU_OPERATOR_COST`, `MIN_JIT_INLINE_ABOVE_COST..=MAX_JIT_INLINE_ABOVE_COST`, `MIN_JIT_OPTIMIZE_ABOVE_COST..=MAX_JIT_OPTIMIZE_ABOVE_COST`), and shared `parse_pg_jit_threshold_guc_input` helper; wired `Action::{SetCpuIndexTupleCost, SetCpuOperatorCost, SetJitInlineAboveCost, SetJitOptimizeAboveCost}`, `Model::session_*` state, prompt prefill, disconnect resets, keymap/discovery metadata, and conditional **Connection details** rows (`CPU idx cost`, `CPU op cost`, `JIT inline cost`, `JIT opt cost`) across `src/app/` and `src/ui/`.
- **Verification**:
  - Focused: `connection::target::tests` (`46 passed`), `app::discovery::tests` (`36 passed`), `ui::keymap::tests` (`38 passed`), `ui::layout::tests` (`150 passed`), `live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_and_clear_on_disconnect` (`1 passed`), `workflow_contract` (`24 passed`), `documentation_matches_the_build` (`26 passed`).
  - Live PostgreSQL 18.7 (`IGNATIUS_TEST_PG_URI`): `live_session_cpu_index_operator_and_jit_inline_optimize_cost_controls_round_trip_against_live_postgresql` passed (`1 passed; 0 failed`), proving live `SET`/`RESET`/`SHOW` round-trips and `DiagnosticKind::Usage` boundary refusals.
  - Full suite (`cargo --locked xtask verify`): `3,239` tests passed across `55` executed non-doc suites (`0` failed, `0` ignored) plus `0` doc-tests (`1` doc-test suite), covering formatting, clippy lints, API documentation, workspace tests, documentation tests, and database-backed plain and TLS PostgreSQL suites; Unix socket integration was an expected skip (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Security (`cargo --locked xtask security`): `7/8` gates passed (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`); `1` skipped (`cargo-deny` not on PATH).

## Statement EXPLAIN ANALYZE VERBOSE, Sample Rows, Distinct Rows & FOR KEY SHARE Ops (`143`, M97) - 16 December 2026

Implemented `143-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops` (`M97`) on
`feat/m97-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops`:

- Extended `StatementOpError` and `WrapKind` in `src/query/statement_ops.rs` with `wrap_statement_in_explain_analyze_verbose_at`, `wrap_statement_in_sample_rows_at`, `wrap_statement_in_distinct_rows_at`, and `toggle_statement_for_key_share_at` (with sidecar unit tests in `src/query/statement_ops/tests.rs` covering comment/CRLF preservation, Neighbor isolation, invalid heads, NOWAIT/SKIP LOCKED stripping, and `ComplexLockClause` refusal).
- Wired `Action::{WrapStatementInExplainAnalyzeVerbose, WrapStatementInSampleRows, WrapStatementInDistinctRows, ToggleStatementForKeyShare}` (`wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, `toggle-statement-for-key-share`) and `StatementTransformKind` across `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`, with discovery, keymap, reducer, and live PostgreSQL 18.7 integration tests.
- Full `cargo --locked xtask verify` passed (`3,236` tests across `54` non-empty executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7 over plain TCP and TLS; Unix socket skipped cleanly with `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Results Cell IS DISTINCT FROM, Column NOT BETWEEN, Row TOML & Table TOML (`142`, M96) - 16 December 2026

Implemented `142-results-cell-is-distinct-column-not-between-row-toml-and-table-toml` (`M96`) on
`feat/m96-results-cell-is-distinct-column-not-between-row-toml-and-table-toml`:

- Extended `CellComparisonOp` with `IsDistinctFrom` (`build_cell_is_distinct_clause`), shared range-clause helper `build_column_range_clause` across `build_column_between_clause` and `build_column_not_between_clause`, and added TOML 1.0 formatters (`format_toml_basic_string`, `format_toml_key`, `build_row_toml`, `build_table_toml`) in `src/query/copy_sql.rs`, verified with `toml::from_str` round-trips in `src/query/copy_sql/tests.rs`.
- Wired `Action::{InsertCellIsDistinctClause, InsertColumnNotBetweenClause, CopyRowToml, CopyTableToml}` (`insert-cell-is-distinct-clause`, `insert-column-not-between-clause`, `copy-row-toml`, `copy-table-toml`) and `CopyKind::{RowToml, TableToml}` across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with discovery, keymap, review, reducer, and live PostgreSQL 18.7 integration tests.
- Full `cargo --locked xtask verify` passed (`3,233` tests across `54` non-empty executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7 over plain TCP and TLS; Unix socket skipped cleanly with `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Object Autovacuum Thresholds, Unused Indexes, Column Grants & Pattern Profile SQL (`141`, M95) - 16 December 2026

Implemented `141-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql` (`M95`) on
`feat/m95-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql`:

- Implemented PG 14-18 compatible, `validate_table`/`validate_identifier` and
  `MAX_OBJECT_SQL_BYTES` guarded builders
  `build_table_autovacuum_thresholds_sql`, `build_table_unused_indexes_sql`,
  `build_table_column_grants_sql`, and `build_column_pattern_profile_sql` in
  `src/query/object_sql.rs` with sidecar unit tests in
  `src/query/object_sql/tests.rs`.
- Wired `Action::{ObjectTableAutovacuumThresholds, ObjectTableUnusedIndexes,
  ObjectTableColumnGrants, ObjectColumnPatternProfile}`
  (`object-table-autovacuum-thresholds`, `object-table-unused-indexes`,
  `object-table-column-grants`, `object-column-pattern-profile`) and
  `ObjectQuickSqlKind::{TableAutovacuumThresholds, TableUnusedIndexes,
  TableColumnGrants, ColumnPatternProfile}` across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` with
  relation-kind gating, single-undo editor drafts, discovery/keymap/reducer unit
  tests, and live PostgreSQL 18.7 integration coverage in
  `tests/postgres_integration.rs`.
- Full `cargo --locked xtask verify` passed (`3,230` tests across `54` non-empty
  executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7
  over plain TCP and TLS; Unix socket skipped cleanly with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed
  `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Query Plan Values Scan, Unique & Result Jumps + Graphviz DOT Copy (`140`, M94) - 16 December 2026

Implemented `140-plan-values-scan-unique-result-jumps-and-dot-copy` (`M94`) on
`feat/m94-plan-values-scan-unique-result-jumps-and-dot-copy`:

- Retained `One-Time Filter` in `DISPLAY_FACTS`, implemented
  `PlanNode::{is_values_scan, is_unique_node, is_result_node}`,
  `PlanDocument::{values_scan_paths, unique_node_paths, result_node_paths,
  render_dot}` (sharing `format_node_graph_label` with Mermaid export and
  escaping quotes/backslashes/controls), markdown/JSON summary counts, and
  `PlanView::jump_to_next_{values_scan,unique,result}` in `src/query/plan.rs`
  and `src/app/plan.rs`.
- Wired `Action::{PlanJumpValuesScan, PlanJumpUnique, PlanJumpResult,
  CopyPlanDot}` (`plan-jump-values-scan`, `plan-jump-unique`,
  `plan-jump-result`, `copy-plan-dot`) and `CopyKind::PlanDot` across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` with
  unit, discovery, keymap, review, offline reducer, and live PostgreSQL 18.7
  integration coverage.
- Full `cargo --locked xtask verify` passed (`3,227` tests across `54` non-empty
  executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7
  over plain TCP and TLS; Unix socket skipped cleanly with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed
  `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Live Session CPU Tuple Cost, Parallel Setup/Tuple Costs & JIT Above Cost Controls (`139`, M93) - 16 December 2026

Implemented `139-live-session-cpu-tuple-parallel-costs-and-jit-above-cost-controls`
(`M93`) on
`feat/m93-live-session-cpu-tuple-parallel-costs-and-jit-above-cost-controls`:

- Extended `SessionPlannerGuc` with `CpuTupleCost`, `ParallelSetupCost`,
  `ParallelTupleCost`, and `JitAboveCost` (`MIN_*`/`MAX_*` bounds and
  `parse_*_input` validators in `src/connection/target.rs`, re-exported in
  `src/connection/mod.rs`), normalizing `-0.0` to `"0"` and supporting `-1` or
  `0..=10000000` for `jit_above_cost`.
- Wired `Action::{SetCpuTupleCost, SetParallelSetupCost, SetParallelTupleCost,
  SetJitAboveCost}` and `Model::session_{cpu_tuple_cost,parallel_setup_cost,
  parallel_tuple_cost,jit_above_cost}` across `message.rs`, `model.rs`,
  `ui/keymap.rs`, `discovery.rs`, `ui/widgets/palette.rs` (conditional
  **Connection details** rows with `overlay_box` height `72`), and `update.rs`
  with unit, discovery, keymap, layout, reducer, and live PostgreSQL 18.7
  round-trip coverage.
- Full `cargo --locked xtask verify` passed (`3,223` tests across `54` non-empty
  executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7
  over plain TCP and TLS; Unix socket skipped cleanly with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed
  `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Statement EXPLAIN VERBOSE SETTINGS, Duplicate Rows, Temp Table Drop & FOR NO KEY UPDATE Ops (`138`, M92) - 16 December 2026

Implemented `138-statement-explain-verbose-settings-duplicate-rows-temp-drop-and-for-no-key-update-ops`
(`M92`) on
`feat/m92-statement-explain-verbose-settings-duplicate-rows-temp-drop-and-for-no-key-update-ops`:

- Implemented `wrap_statement_in_explain_verbose_settings_at`,
  `wrap_statement_in_duplicate_rows_at`, `wrap_statement_in_temp_table_drop_at`,
  multi-word `toggle_statement_row_lock_at`, and
  `toggle_statement_for_no_key_update_at` in `src/query/statement_ops.rs` with
  statement isolation, leading comment preservation, and single-undo safety.
- Wired `Action::{WrapStatementInExplainVerboseSettings,
  WrapStatementInDuplicateRows, WrapStatementInTempTableDrop,
  ToggleStatementForNoKeyUpdate}` across `message.rs`, `ui/keymap.rs`,
  `discovery.rs`, and `update.rs` with unit, discovery, keymap, offline
  reducer, and live PostgreSQL 18.7 integration coverage.
- Rebased cleanly onto `main` (`b2c8f11`, PR #354 fixing multi-address DNS
  `Tls`/`Authentication` error precedence); full `cargo --locked xtask verify`
  passed (`3,220` tests across `54` non-empty executed suites of `55` + `0`
  doc-tests against disposable PostgreSQL 18.7 over plain TCP and TLS; Unix
  socket skipped cleanly with `IGNATIUS_TEST_PG_SOCKET_URI` unset) and
  `cargo --locked xtask security` passed `7/8` gates (`cargo-deny` skipped as
  not on `PATH`).

## Results Cell IS NOT DISTINCT FROM, Column BETWEEN, Row HTML & Table SQL VALUES (`137`, M91) - 16 December 2026

Implemented `137-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values`
(`M91`) on
`feat/m91-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values`:

- Implemented `build_cell_is_not_distinct_clause`, `build_column_between_clause`,
  `build_row_html`, and `build_table_sql_values` in `src/query/copy_sql.rs`,
  extending `CellComparisonOp` with `IsNotDistinctFrom`, supporting numeric vs
  lexicographical `BETWEEN` bounds, vertical `Column`/`Value` HTML `<table>`
  output with `<em>NULL</em>`, and standalone SQL `VALUES` tuples.
- Wired `Action::{InsertCellIsNotDistinctClause, InsertColumnBetweenClause,
  CopyRowHtml, CopyTableSqlValues}`, `CopyKind::{RowHtml, TableSqlValues}`,
  `CellWherePredicate::IsNotDistinctFrom`, and
  `ColumnCollectionSqlKind::BetweenClause` across `message.rs`, `model.rs`,
  `ui/keymap.rs`, `discovery.rs`, `ui/review.rs`, and `update.rs` with unit,
  discovery, review, offline reducer, and live PostgreSQL 18.7 integration
  coverage.
- Full `cargo --locked xtask verify` passed (`3,216` tests across `54` non-empty
  executed suites of `55` + `0` doc-tests against disposable PostgreSQL 18.7
  over plain TCP and TLS; Unix socket skipped cleanly with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security` passed
  `7/8` gates (`cargo-deny` skipped as not on `PATH`).

## Object Replica Identity, Column Defaults, Bloat Estimate & Column Cardinality SQL (`136`, M90) - 16 December 2026

Implemented `136-object-replica-identity-defaults-bloat-and-column-cardinality-sql`
(`M90`) on
`feat/m90-object-replica-identity-defaults-bloat-and-column-cardinality-sql`:

- Implemented `build_table_replica_identity_sql`,
  `build_table_column_defaults_sql`, `build_table_bloat_estimate_sql`, and
  `build_column_cardinality_sql` in `src/query/object_sql.rs` with strict
  identifier/NUL validation, regclass/identifier quoting, and 1 MiB byte-cap
  enforcement.
- Wired `Action::{ObjectTableReplicaIdentity, ObjectTableColumnDefaults,
  ObjectTableBloatEstimate, ObjectColumnCardinality}`
  (`object-table-replica-identity`, `object-table-column-defaults`,
  `object-table-bloat-estimate`, `object-column-cardinality`) and
  `ObjectQuickSqlKind` variants across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md`.
- Focused tests: `query::object_sql::tests` (27 passed), `app::discovery::tests`
  (36 passed), `ui::keymap::tests` (38 passed),
  `object_replica_identity_defaults_bloat_and_column_cardinality_work_cleanly`
  (1 passed), and live PostgreSQL 18.7 integration test
  `object_replica_identity_defaults_bloat_and_column_cardinality_sql_execute_against_live_postgresql`
  (1 passed).
- Full gates: `cargo --locked xtask verify` passed (`3,213` tests across `54`
  non-empty executed suites of `55` auto-discovered binaries plus doc-tests)
  with disposable PG 18.7; `workflow_contract` passed (`24/24`);
  `documentation_matches_the_build` passed (`26/26`); `cargo --locked xtask
  security` passed `7/8` gates (`cargo-deny` skipped because it is not on
  `PATH`).

## Query Plan Subquery Scan, SetOp & LockRows Jumps + Mermaid Copy (`135`, M89) - 16 December 2026

Implemented `135-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy`
(`M89`) on `feat/m89-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy`:

- Retained `Command` in `DISPLAY_FACTS` and implemented
  `PlanNode::{is_subquery_scan, is_setop_node, is_lock_rows_node}`,
  `PlanDocument::{subquery_scan_paths, setop_node_paths, lock_rows_paths, render_mermaid}`,
  and `PlanView::jump_to_next_{subquery_scan,setop,lock_rows}` across
  `src/query/plan.rs` and `src/app/plan.rs`.
- Wired `Action::{PlanJumpSubqueryScan, PlanJumpSetOp, PlanJumpLockRows,
  CopyPlanMermaid}` (`plan-jump-subquery-scan`, `plan-jump-setop`,
  `plan-jump-lock-rows`, `copy-plan-mermaid`) and `CopyKind::PlanMermaid`
  through `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md`.
- Focused tests: `query::plan::tests` (17 passed), `app::plan::tests` (13
  passed), `app::discovery::tests` (36 passed), `ui::keymap::tests` (38 passed),
  `ui::review::tests` (12 passed),
  `plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_end_to_end` (1
  passed), and live PostgreSQL 18.7 integration test
  `plan_subquery_setop_lock_rows_jumps_and_mermaid_copy_work_against_live_postgresql`
  (1 passed).
- Full gates: `cargo --locked xtask verify` passed (`3,210` tests across `54`
  non-empty executed suites of `55` auto-discovered binaries plus doc-tests)
  with disposable PG 18.7; `workflow_contract` passed (`24/24`);
  `documentation_matches_the_build` passed (`26/26`); `cargo --locked xtask
  security` passed `7/8` gates (`cargo-deny` skipped because it is not on
  `PATH`).

## Live Session Plan Cache Mode, Constraint Exclusion, Parallel Leader & Hash Mem Controls (`134`, M88) - 16 December 2026

Implemented `134-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls`
(`M88`) on
`feat/m88-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls`:

- Extended `SessionPlannerGuc` in `src/connection/target.rs` and `src/connection/mod.rs`
  with `PlanCacheMode`, `ConstraintExclusion`, `ParallelLeaderParticipation`, and
  `HashMemMultiplier`, adding `MIN_HASH_MEM_MULTIPLIER` (`1.0`),
  `MAX_HASH_MEM_MULTIPLIER` (`1000.0`), `parse_plan_cache_mode_input`,
  `parse_constraint_exclusion_input`, and `parse_hash_mem_multiplier_input`.
- Wired `Action::{SetPlanCacheMode, SetConstraintExclusion,
  SetParallelLeaderParticipation, SetHashMemMultiplier}` (`set-plan-cache-mode`,
  `set-constraint-exclusion`, `set-parallel-leader-participation`,
  `set-hash-mem-multiplier`), `Model` fields, disconnect cleanup, **Connection
  details** rows, and prompt/confirm flows across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`,
  `src/ui/widgets/palette.rs`, and `src/app/update.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md`.
- Focused tests: `connection::target::tests` (44 passed),
  `app::discovery::tests` (36 passed), `ui::keymap::tests` (38 passed),
  `ui::layout::tests` (150 passed),
  `live_session_plan_cache_constraint_exclusion_parallel_leader_and_hash_mem_work`
  (1 passed), and live PostgreSQL 18.7 integration test
  `live_session_plan_cache_hash_mem_parallel_leader_and_constraint_exclusion_controls_round_trip_against_live_postgresql`
  (1 passed).
- Full gates: `cargo --locked xtask verify` passed (`3,206` tests across `54`
  non-empty executed suites of `55` auto-discovered binaries plus doc-tests)
  with disposable PG 18.7; `workflow_contract` passed (`24/24`);
  `documentation_matches_the_build` passed (`26/26`); `cargo --locked xtask
  security` passed `7/8` gates (`cargo-deny` skipped because it is not on
  `PATH`).

## Statement EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON), Result Checksum, Cursor & FOR SHARE Ops (`133`, M87) - 15 December 2026

Implemented `133-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops`
(`M87`) on
`feat/m87-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops`:

- Added four configurable single-statement Editor transforms in
  `src/query/statement_ops.rs` and wired them across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`:
  `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`,
  `wrap-statement-in-declare-cursor`, and `toggle-statement-for-share`
  (sharing `toggle_statement_row_lock_at` with `toggle-statement-for-update`).
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md`.
- Focused tests: `query::statement_ops::tests` (19 passed),
  `app::discovery::tests` (36 passed), `ui::keymap::tests` (38 passed),
  `statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_offline`
  (1 passed), and live PostgreSQL 18.7 integration test
  `statement_explain_analyze_json_result_checksum_cursor_and_for_share_work_against_live_postgresql`
  (1 passed).
- Full gates: `cargo --locked xtask verify` passed (`3,203` tests across `54`
  non-empty executed suites of `55` auto-discovered binaries plus doc-tests)
  with disposable PG 18.7; `workflow_contract` passed (`24/24`);
  `documentation_matches_the_build` passed; `cargo --locked xtask security`
  passed `7/8` gates (`cargo-deny` skipped because it is not on `PATH`).

## Results Cell NOT ILIKE, Column VALUES CTE, Table HTML & Column Markdown List (`132`, M86) - 15 December 2026

Implemented `132-results-cell-not-ilike-column-values-cte-table-html-and-column-markdown-list`
(`M86`) on
`feat/m86-results-cell-not-ilike-column-values-cte-table-html-and-column-markdown-list`:

- Shared `build_cell_ilike_predicate` across `build_cell_ilike_clause` and
  `build_cell_not_ilike_clause`, and implemented `build_column_values_cte`,
  `build_table_html`, and `build_column_markdown_list` in
  `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`), escaping LIKE
  wildcards and HTML entities cleanly, preserving `<em>NULL</em>` cells,
  flattening newlines before Markdown bullet sanitization, and enforcing
  NUL/1 MiB bounds.
- Wired `Action::{InsertCellNotIlikeClause, InsertColumnValuesCte,
  CopyTableHtml, CopyColumnMarkdownList}` and `CopyKind::{TableHtml,
  ColumnMarkdownList}` with `CellWherePredicate::NotIlike`,
  `ColumnCollectionSqlKind::ValuesCte`, value-free OSC 52 confirmation review,
  and stale selection/opt-in checks across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`,
  `src/ui/review.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of escaped
  `NOT ILIKE` and `WITH vals(...) AS (VALUES ...)` plus HTML table and Markdown
  list formatting against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::copy_sql::tests` (20),
  `app::discovery::tests` (36), `ui::keymap::tests` (38), `ui::review::tests`
  (12),
  `results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_cleanly`
  (1), live PostgreSQL 18.7
  `results_cell_not_ilike_column_values_cte_table_html_and_column_markdown_list_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,200 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Object Inheritance, Comments, Referencing Views & Case Conflicts SQL (`131`, M85) - 15 December 2026

Implemented `131-object-inheritance-comments-referencing-views-and-column-case-conflicts-sql`
(`M85`) on
`feat/m85-object-inheritance-comments-referencing-views-and-column-case-conflicts-sql`:

- Implemented `build_table_inheritance_sql`, `build_table_comments_sql`,
  `build_table_referencing_views_sql`, and `build_column_case_conflicts_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`) with
  regclass/identifier quoting, single-quote escaping, and
  `MAX_OBJECT_SQL_BYTES` bounds.
- Wired `Action::{ObjectTableInheritance, ObjectTableComments,
  ObjectTableReferencingViews, ObjectColumnCaseConflicts}`
  (`object-table-inheritance`, `object-table-comments`,
  `object-table-referencing-views`, `object-column-case-conflicts`) and
  `ObjectQuickSqlKind` variants across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs` and `src/app/update/tests.rs`), enforcing
  relation-kind gating and single-undo non-executing editor drafting.
- Added live PostgreSQL integration test
  `object_inheritance_comments_referencing_views_and_column_case_conflicts_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of all four
  queries against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::object_sql::tests` (26),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `object_inheritance_comments_referencing_views_and_column_case_conflicts_work_cleanly`
  (1), live PostgreSQL 18.7
  `object_inheritance_comments_referencing_views_and_column_case_conflicts_sql_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,197 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Query Plan TID Scan, Window & Multi-Loop Jumps + NDJSON Copy (`130`, M84) - 15 December 2026

Implemented `130-plan-tid-scan-window-multi-loop-jumps-and-ndjson-copy`
(`M84`) on
`feat/m84-plan-tid-scan-window-multi-loop-jumps-and-ndjson-copy`:

- Retained `"Run Condition"` and `"TID Cond"` in `DISPLAY_FACTS`, added
  `PlanNode::{is_tid_scan, is_window_node, has_multi_loop}`,
  `PlanDocument::{tid_scan_paths, window_node_paths, multi_loop_paths,
  render_ndjson}`, `"multi_loop"` markers and `"tid-scan"`/`"window"`/
  `"multi-loop"` flags, and `PlanView::jump_to_next_{tid_scan,window,multi_loop}`
  in `src/query/plan.rs` and `src/app/plan.rs` (+ `src/query/plan/tests.rs` and
  `src/app/plan/tests.rs`).
- Wired `Action::{PlanJumpTidScan, PlanJumpWindow, PlanJumpMultiLoop,
  CopyPlanNdjson}` (`plan-jump-tid-scan`, `plan-jump-window`,
  `plan-jump-multi-loop`, `copy-plan-ndjson`) and `CopyKind::PlanNdjson`
  across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `Tid Scan`, `WindowAgg`,
  multi-loop (`Actual Loops >= 3`) jumps, and line-by-line `render_ndjson()`
  against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::plan::tests` (16),
  `app::plan::tests` (12), `app::discovery::tests` (36), `ui::keymap::tests`
  (38), `ui::review::tests` (12),
  `plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_end_to_end` (1),
  live PostgreSQL 18.7
  `plan_tid_scan_window_multi_loop_jumps_and_ndjson_copy_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,194 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Live Session TID Scan, Async Append, GEQO & Statistics Target Controls (`129`, M83) - 15 December 2026

Implemented `129-live-session-tidscan-async-append-geqo-and-statistics-target-controls`
(`M83`) on
`feat/m83-live-session-tidscan-async-append-geqo-and-statistics-target-controls`:

- Extended `SessionPlannerGuc` with `EnableTidscan`, `EnableAsyncAppend`, `Geqo`,
  and `DefaultStatisticsTarget` and added
  `MIN_DEFAULT_STATISTICS_TARGET` (`1`), `MAX_DEFAULT_STATISTICS_TARGET`
  (`10_000`), and `parse_default_statistics_target_input` in
  `src/connection/target.rs` and `src/connection/mod.rs` (+
  `src/connection/target/tests.rs`).
- Wired `Action::{SetEnableTidscan, SetEnableAsyncAppend, SetGeqo,
  SetDefaultStatisticsTarget}` (`set-enable-tidscan`, `set-enable-async-append`,
  `set-geqo`, `set-default-statistics-target`), `Model` fields,
  `NamePrompt::for_planner_guc`, **Connection details** conditional rows (`TID
  scan`, `Async append`, `GEQO`, `Stats target` with `Token::Warning` when
  default-on booleans are `off` or `Stats target` != `100`), and disconnect/reconnect
  cleanup across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `live_session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying parameterized
  `pg_catalog.set_config` and `RESET` with `SHOW` read-back against disposable
  PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `connection::target::tests` (43),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `header_shows_elevated_isolation_badge_and_connection_details_surface_backend_and_isolation`
  (1),
  `session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_and_clear_on_disconnect`
  (1), live PostgreSQL 18.7
  `live_session_tidscan_async_append_geqo_and_statistics_target_controls_round_trip_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,190 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Statement EXPLAIN (ANALYZE, BUFFERS), Row JSON, Distinct Count & OFFSET Ops (`128`, M82) - 15 December 2026

Implemented `128-statement-explain-analyze-buffers-row-json-distinct-count-and-offset-ops`
(`M82`) on
`feat/m82-statement-explain-analyze-buffers-row-json-distinct-count-and-offset-ops`:

- Extended `StatementOpError` and `WrapKind` and implemented
  `wrap_statement_in_explain_analyze_buffers_at`, `wrap_statement_in_row_json_at`,
  `wrap_statement_in_distinct_count_at`, and `toggle_statement_offset_at` in
  `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`),
  isolating only the active statement under the cursor, composing cleanly with
  preceding `LIMIT` clauses, stripping simple `OFFSET <n> [ROW|ROWS]`, and
  refusing `FETCH`/`FOR UPDATE`/`OFFSET` non-trailing or duplicate shapes.
- Wired `Action::{WrapStatementInExplainAnalyzeBuffers, WrapStatementInRowJson,
  WrapStatementInDistinctCount, ToggleStatementOffset}` and
  `StatementTransformKind` variants (`wrap-statement-in-explain-analyze-buffers`,
  `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`,
  `toggle-statement-offset`) across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs` and `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of
  `EXPLAIN (ANALYZE, BUFFERS)`, `to_jsonb(sub) AS row_json`,
  `count(DISTINCT sub)` vs `count(*)`, and composable `OFFSET 100` toggling
  against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::statement_ops::tests` (18),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_offline`
  (1), live PostgreSQL 18.7
  `statement_explain_analyze_buffers_row_json_distinct_count_and_offset_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,187 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Results Cell ILIKE, Column unnest CTE, Columnar JSON & SQL Literals (`127`, M81) - 15 December 2026

Implemented `127-results-cell-ilike-column-unnest-cte-columnar-json-and-sql-literals`
(`M81`) on
`feat/m81-results-cell-ilike-column-unnest-cte-columnar-json-and-sql-literals`:

- Implemented `build_cell_ilike_clause`, `build_column_unnest_cte`,
  `build_table_columnar_json`, and `build_column_sql_literals` in
  `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`), escaping `%`,
  `_`, `\`, and `'` in `ILIKE ... ESCAPE '\'`, deduplicating `unnest(ARRAY[...])`
  and SQL literals cleanly, preserving `null` slots in columnar JSON arrays,
  and enforcing empty/NUL/1 MiB bounds.
- Wired `Action::{InsertCellIlikeClause, InsertColumnUnnestCte,
  CopyTableColumnarJson, CopyColumnSqlLiterals}` and
  `CopyKind::{TableColumnarJson, ColumnSqlLiterals}` with `CellWherePredicate`,
  `ColumnCollectionSqlKind::UnnestCte`, value-free OSC 52 confirmation review,
  and selection/generation staleness guards across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`,
  `src/ui/review.rs`, and `src/app/update.rs` (+ `src/app/discovery/tests.rs`,
  `src/ui/review/tests.rs`, and `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_against_live_postgresql`
  in `tests/postgres_integration.rs` executing escaped `ILIKE ... ESCAPE '\'`,
  `unnest(ARRAY[...])` CTE, `jsonb_each(<columnar_json>::jsonb)`, and
  `WHERE note IN (<sql_literals>)` against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::copy_sql::tests` (19),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `ui::review::tests` (12),
  `results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_cleanly`
  (1), live PostgreSQL 18.7
  `results_cell_ilike_column_unnest_cte_columnar_json_and_sql_literals_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,184 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Object Tree Publications, Extended Stats, Index I/O & Column Whitespace SQL (`126`, M80) - 15 December 2026

Implemented `126-object-publications-extended-stats-index-io-and-column-whitespace-sql`
(`M80`) on
`feat/m80-object-publications-extended-stats-index-io-and-column-whitespace-sql`:

- Implemented `build_table_publications_sql`, `build_table_extended_stats_sql`,
  `build_table_index_io_sql`, and `build_column_whitespace_check_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`), enforcing
  identifier/NUL validation, single-quote and regclass escaping,
  PostgreSQL 14-18 catalog compatibility, and `MAX_OBJECT_SQL_BYTES` caps.
- Wired `Action::{ObjectTablePublications, ObjectTableExtendedStats,
  ObjectTableIndexIo, ObjectColumnWhitespaceCheck}`
  (`object-table-publications`, `object-table-extended-stats`,
  `object-table-index-io`, `object-column-whitespace-check`) and
  `ObjectQuickSqlKind::{TablePublications, TableExtendedStats, TableIndexIo,
  ColumnWhitespaceCheck}` with `is_table_relation`, `is_sized_relation`, and
  `is_queryable_relation` column gating across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs` and `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `object_publications_extended_stats_index_io_and_column_whitespace_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of all four
  queries (publications schema shape, `CREATE STATISTICS` catalog metadata,
  `pg_statio_user_indexes` primary key I/O row, and exact whitespace / control /
  non-ASCII / NULL counts) against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::object_sql::tests` (25),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `object_publications_extended_stats_index_io_and_column_whitespace_work_cleanly`
  (1), live PostgreSQL 18.7
  `object_publications_extended_stats_index_io_and_column_whitespace_sql_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,181 tests across 55
  executed test suites plus 0-test doc-tests** (0 failed, 0 ignored) including
  disposable PostgreSQL 18.7 plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix
  socket suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`). Remaining unverified
  offline/live surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver,
  NVDA, and NFS locking.

## Query Plan Limit, ModifyTable & Function Scan Jumps + YAML Copy (`125`, M79) - 15 December 2026

Implemented `125-plan-limit-modify-table-function-scan-jumps-and-yaml-copy`
(`M79`) on
`feat/m79-plan-limit-modify-table-function-scan-jumps-and-yaml-copy`:

- Extended `DISPLAY_FACTS` (`"Conflict Resolution"`, `"Operation"`),
  `PlanNode::{is_limit_node, is_modify_table, is_function_scan}`,
  `PlanDocument::{limit_node_paths, modify_table_paths, function_scan_paths,
  render_yaml}`, `node_flags` (`limit`, `modify_table`, `function_scan`),
  `render_markdown`, and `render_json` in `src/query/plan.rs` (+
  `src/query/plan/tests.rs`), and added `PlanView::jump_to_next_limit`,
  `jump_to_next_modify_table`, and `jump_to_next_function_scan` in
  `src/app/plan.rs` (+ `src/app/plan/tests.rs`).
- Wired `Action::{PlanJumpLimit, PlanJumpModifyTable, PlanJumpFunctionScan,
  CopyPlanYaml}` (`plan-jump-limit`, `plan-jump-modify-table`,
  `plan-jump-function-scan`, `copy-plan-yaml`) and `CopyKind::PlanYaml` with
  shared `begin_copy_plan_document` helper and OSC 52 confirmation review /
  generation staleness handling across `src/app/message.rs`, `src/app/model.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, `src/ui/review.rs`, and
  `src/app/update.rs` (+ `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`,
  and `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `EXPLAIN (ANALYZE, BUFFERS,
  FORMAT JSON)` on `generate_series(1, 20) LIMIT 5` plus non-executing
  `EXPLAIN (FORMAT JSON) DELETE FROM orders WHERE false` (`Limit`,
  `Function Scan`, `ModifyTable` jumps and YAML copy output) against
  disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::plan::tests` (15),
  `app::plan::tests` (11), `app::discovery::tests` (39), `ui::keymap::tests`
  (40), `ui::review::tests` (122),
  `plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_cleanly` (1),
  live PostgreSQL 18.7
  `plan_limit_modify_table_function_scan_jumps_and_yaml_copy_work_against_live_postgresql`
  (1), `cli_contract` (96), `documentation_matches_the_build` (26), and
  `workflow_contract` (24) passed; full `cargo --locked xtask verify` passed
  **3,178 tests across 55 executed test suites plus 0-test doc-tests** (0
  failed, 0 ignored) including disposable PostgreSQL 18.7 plain and TLS
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`). Remaining unverified offline/live
  surfaces: installed Warp, Windows Terminal, Linux/WSL, VoiceOver, NVDA, and
  NFS locking.

## Live Session Parallel Append, Partitionwise & GEQO Threshold Controls (`124`, M78) - 14 December 2026

Implemented `124-live-session-parallel-append-partitionwise-and-geqo-threshold-controls`
(`M78`) on
`feat/m78-live-session-parallel-append-partitionwise-and-geqo-threshold-controls`:

- Extended `SessionPlannerGuc` in `src/connection/target.rs` and
  `src/connection/mod.rs` (+ `src/connection/target/tests.rs`) with
  `EnableParallelAppend`, `EnablePartitionwiseJoin`,
  `EnablePartitionwiseAggregate`, and `GeqoThreshold` (`MIN_GEQO_THRESHOLD = 2`,
  `MAX_GEQO_THRESHOLD = 1000`, `parse_geqo_threshold_input`), validating bool
  aliases, bounded integers (`2..=1000`), and `RESET` aliases before executing
  parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW`
  read-back under `user_sql_gate`.
- Wired `Action::{SetEnableParallelAppend, SetEnablePartitionwiseJoin,
  SetEnablePartitionwiseAggregate, SetGeqoThreshold}`
  (`set-enable-parallel-append`, `set-enable-partitionwise-join`,
  `set-enable-partitionwise-aggregate`, `set-geqo-threshold`) plus `Model`
  session fields, disconnect/reset cleanup, and conditional `Parallel append`,
  `Partitionwise join`, `Partitionwise agg`, and `GEQO threshold` rows in
  **Connection details** (`overlay_box` max height `62`) across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `live_session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live round-trips and `RESET`
  defaults (`on`/`off`/`off`/`12`) plus `DiagnosticKind::Usage` rejections
  against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `connection::target::tests` (42),
  `app::discovery::tests` (39), `ui::keymap::tests` (40),
  `header_shows_elevated_isolation_badge_and_connection_details_surface_backend_and_isolation`
  (1),
  `session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_and_clear_on_disconnect`
  (1), live PostgreSQL 18.7
  `live_session_parallel_append_partitionwise_and_geqo_threshold_controls_round_trip_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,174 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Statement NOT EXISTS, jsonb_pretty, EXPLAIN JSON & FETCH FIRST Ops (`123`, M77) - 14 December 2026

Implemented `123-statement-not-exists-json-pretty-explain-json-and-fetch-first-ops`
(`M77`) on
`feat/m77-statement-not-exists-json-pretty-explain-json-and-fetch-first-ops`:

- Extended `StatementOpError` and `WrapKind` and implemented
  `wrap_statement_in_not_exists_at`, `wrap_statement_in_json_pretty_at`,
  `wrap_statement_in_explain_json_at`, and `toggle_statement_fetch_first_at`
  in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`),
  isolating only the statement under the cursor, preserving neighboring
  statements, leading comments, and CRLF/LF endings, toggling simple trailing
  `FETCH FIRST|NEXT [<n>] ROW|ROWS ONLY` clauses safely, and enforcing
  `MAX_STATEMENT_OP_BYTES`.
- Wired `Action::{WrapStatementInNotExists, WrapStatementInJsonPretty,
  WrapStatementInExplainJson, ToggleStatementFetchFirst}`
  (`wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`,
  `wrap-statement-in-explain-json`, `toggle-statement-fetch-first`) and
  `StatementTransformKind` variants across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs` and `src/app/update/tests.rs`) as single undoable
  offline editor transforms with zero SQL execution.
- Added live PostgreSQL integration test
  `statement_not_exists_json_pretty_explain_json_and_fetch_first_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution against
  disposable PostgreSQL 18.7 (`SELECT NOT EXISTS`, `jsonb_pretty`,
  `EXPLAIN (FORMAT JSON)` parsed via `PlanDocument`, and `FETCH FIRST 100 ROWS
  ONLY` 100-row bounding and 150-row removal restore).
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::statement_ops::tests` (17),
  `app::discovery::tests` (39), `ui::keymap::tests` (40),
  `statement_not_exists_json_pretty_explain_json_and_fetch_first_work_offline`
  (1), live PostgreSQL 18.7
  `statement_not_exists_json_pretty_explain_json_and_fetch_first_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,171 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Results Column <> ALL, Negated WHERE, Table YAML & Column JSON Array (`122`, M76) - 14 December 2026

Implemented `122-results-column-not-any-cell-not-equal-table-yaml-and-column-json-array`
(`M76`) on
`feat/m76-results-column-not-any-cell-not-equal-table-yaml-and-column-json-array`:

- Implemented `build_column_not_any_clause`, `build_not_where_clause`,
  `build_table_yaml`, and `build_column_json_array` in
  `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`), sharing
  `build_cell_where_clause` and `build_column_array_predicate` helpers and
  enforcing identifier quoting, empty/NUL refusal, SQL literal escaping, YAML
  1.2 quoting, JSON `null` preservation in row order, `DEFAULT_IN_LIST_MAX_VALUES`
  / `MAX_TABLE_COPY_ROWS` caps, and `MAX_COPY_SQL_BYTES`.
- Wired `Action::{InsertColumnNotAnyClause, InsertCellNotEqualClause,
  CopyTableAsYaml, CopyColumnJsonArray}` (`insert-column-not-any-clause`,
  `insert-cell-not-equal-clause`, `copy-table-yaml`, `copy-column-json-array`),
  `CopyKind::{TableYaml, ColumnJsonArray}`,
  `ColumnCollectionSqlKind::NotAnyClause`, and `insert_cell_where_predicate`
  across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and
  `src/app/update/tests.rs`), drafting SQL into the active editor as a single
  undoable edit without executing and routing YAML/JSON exports through opt-in
  OSC 52 confirmation review with stale-selection rejection.
- Added live PostgreSQL integration test
  `results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `<> ALL(ARRAY[...])`,
  negated `WHERE` (`<>` and `IS NOT NULL`), and `jsonb_array_elements_text`
  round-tripping plus table YAML generation against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::copy_sql::tests` (18),
  `app::discovery::tests` (39), `ui::keymap::tests` (40), `ui::review::tests`
  (122), `results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_end_to_end`
  (1), live PostgreSQL 18.7
  `results_column_not_any_cell_not_equal_table_yaml_and_column_json_array_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,168 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Object Rules, Sequences, Dependencies & Column Percentiles SQL (`121`, M75) - 14 December 2026

Implemented `121-object-rules-sequences-dependencies-and-column-percentiles-sql`
(`M75`) on
`feat/m75-object-rules-sequences-dependencies-and-column-percentiles-sql`:

- Implemented `build_table_rules_sql`, `build_table_sequences_sql`,
  `build_table_dependencies_sql`, and `build_column_percentiles_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`), enforcing
  empty-identifier/NUL refusal, identifier quoting, single-quote `regclass`
  escaping, `pg_toast` filtering, and `MAX_OBJECT_SQL_BYTES`.
- Wired `Action::{ObjectTableRules, ObjectTableSequences,
  ObjectTableDependencies, ObjectColumnPercentiles}` (`object-table-rules`,
  `object-table-sequences`, `object-table-dependencies`,
  `object-column-percentiles`) and `ObjectQuickSqlKind::{TableRules,
  TableSequences, TableDependencies, ColumnPercentiles}` across
  `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs` (+ `src/app/discovery/tests.rs` and
  `src/app/update/tests.rs`), drafting SQL into the active editor as a single
  undoable edit with relation-kind gating (`is_table_relation` for sequences,
  `is_queryable_relation` for rules/dependencies/percentiles).
- Added live PostgreSQL integration test
  `object_rules_sequences_dependencies_and_column_percentiles_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution against
  disposable PostgreSQL 18.7 (`pg_rewrite` `_RETURN` rule, owned identity
  sequence, dependent view excluding `pg_toast`, and `percentile_disc`
  `p05`..`p99`).
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::object_sql::tests` (24),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `object_rules_sequences_dependencies_and_percentiles` (1), live PostgreSQL
  18.7
  `object_rules_sequences_dependencies_and_column_percentiles_sql_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,165 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Query Plan Merge Join, Materialize & Append Jumps + TSV Copy (`120`, M74) - 14 December 2026

Implemented `120-plan-merge-join-materialize-append-jumps-and-tsv-copy` (`M74`) on
`feat/m74-plan-merge-join-materialize-append-jumps-and-tsv-copy`:

- Retained `Cache Key`, `Cache Mode`, `Cache Hits`, `Cache Misses`,
  `Cache Evictions`, and `Subplans Removed` in `DISPLAY_FACTS`, extracted shared
  `node_flags` and `append_node_delimited` helpers across CSV and TSV exports,
  implemented `PlanNode::{is_merge_join, is_materialize_node, is_append_node}`
  and `PlanDocument::{merge_join_paths, materialize_node_paths,
  append_node_paths, render_tsv}`, updated `render_markdown` and `render_json`
  diagnostic counts, and exposed `PlanView::{jump_to_next_merge_join,
  jump_to_next_materialize, jump_to_next_append}` in `src/query/plan.rs` and
  `src/app/plan.rs` (+ sidecar `tests.rs`).
- Wired `Action::{PlanJumpMergeJoin, PlanJumpMaterialize, PlanJumpAppend,
  CopyPlanTsv}` (`plan-jump-merge-join`, `plan-jump-materialize`,
  `plan-jump-append`, `copy-plan-tsv`) and `CopyKind::PlanTsv` across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and
  `src/app/update/tests.rs`) with opt-in OSC 52 confirmation review and
  staleness re-derivation.
- Added live PostgreSQL integration test
  `plan_merge_join_materialize_append_jumps_and_tsv_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `Merge Join`, `Materialize`,
  and `Append` plan detection/jumps plus TSV export against disposable
  PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::plan::tests` (14),
  `app::plan::tests` (10), `app::discovery::tests` (36), `ui::keymap::tests`
  (38), `ui::review::tests` (12),
  `plan_merge_join_materialize_append_jumps_and_tsv_copy` (1), live PostgreSQL
  18.7
  `plan_merge_join_materialize_append_jumps_and_tsv_copy_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,162 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Live Session Gather Merge, Parallel Hash, Partition Pruning & From Collapse Controls (`119`, M73) - 14 December 2026

Implemented `119-live-session-gathermerge-parallel-hash-partition-pruning-and-from-collapse-controls`
(`M73`) on
`feat/m73-live-session-gathermerge-parallel-hash-partition-pruning-and-from-collapse-controls`:

- Added `MIN_FROM_COLLAPSE_LIMIT` (`1`) / `MAX_FROM_COLLAPSE_LIMIT` (`1000`),
  implemented `parse_from_collapse_limit_input`, and extended
  `SessionPlannerGuc` with `EnableGathermerge`, `EnableParallelHash`,
  `EnablePartitionPruning`, and `FromCollapseLimit` in
  `src/connection/target.rs` and `src/connection/mod.rs` (+
  `src/connection/target/tests.rs`).
- Wired `Action::{SetEnableGathermerge, SetEnableParallelHash,
  SetEnablePartitionPruning, SetFromCollapseLimit}`
  (`set-enable-gathermerge`, `set-enable-parallel-hash`,
  `set-enable-partition-pruning`, `set-from-collapse-limit`) plus `Model`
  fields, prompt hints, disconnect/reconnect cleanup, and **Connection details**
  conditional display rows (`Gather merge`, `Parallel hash`,
  `Partition pruning`, `From collapse`, modal height `58`) across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `pg_catalog.set_config`,
  `RESET`, `SHOW` read-back (`on`, `8`), and `DiagnosticKind::Usage` rejection
  for invalid bounds/control characters against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `connection::target::tests` (41),
  `app::discovery::tests` (36), `ui::keymap::tests` (38), `ui::layout::tests`
  (150),
  `session_gathermerge_parallel_hash_partition_pruning_and_from_collapse` (1),
  live PostgreSQL 18.7
  `session_gathermerge_parallel_hash_partition_pruning_and_from_collapse_controls_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,158 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Statement NOT MATERIALIZED CTE, row_number, PREPARE & ON CONFLICT Toggle (`118`, M72) - 14 December 2026

Implemented `118-statement-not-materialized-cte-row-number-prepare-and-on-conflict` (`M72`) on
`feat/m72-statement-not-materialized-cte-row-number-prepare-and-on-conflict`:

- Implemented `wrap_statement_in_not_materialized_cte_at`,
  `wrap_statement_in_row_number_at`, `wrap_statement_in_prepare_at`, and
  `toggle_statement_on_conflict_do_nothing_at` in `src/query/statement_ops.rs`
  (+ `src/query/statement_ops/tests.rs`), isolating only the active statement
  with leading comment, CRLF, sibling statement, `RETURNING`, `JOIN ... ON`,
  `ComplexOnConflictClause`, and `MAX_STATEMENT_OP_BYTES` protections.
- Wired `Action::{WrapStatementInNotMaterializedCte, WrapStatementInRowNumber,
  WrapStatementInPrepare, ToggleStatementOnConflictDoNothing}`
  (`wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`,
  `wrap-statement-in-prepare`, `toggle-statement-on-conflict-do-nothing`) and
  `StatementTransformKind` variants across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs` (+
  `src/app/discovery/tests.rs`, `src/app/update/tests.rs`) as single-undo
  offline transforms.
- Added live PostgreSQL integration test
  `statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of
  `NOT MATERIALIZED` CTEs, `row_number() OVER ()`, `PREPARE ignatius_stmt AS`
  + `EXECUTE`, and `ON CONFLICT DO NOTHING RETURNING id` against disposable
  PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification: `cargo fmt --all`, focused `query::statement_ops::tests` (16),
  `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `statement_not_materialized_cte_row_number_prepare_and_on_conflict` (1), live
  PostgreSQL 18.7
  `statement_not_materialized_cte_row_number_prepare_and_on_conflict_work_against_live_postgresql`
  (1), `documentation_matches_the_build` (26), and `workflow_contract` (24)
  passed; full `cargo --locked xtask verify` passed **3,155 tests across 56
  test suites** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Results Column = ANY, NOT IN, VALUES CTE & Row YAML Copy (`117`, M71) - 14 December 2026

Implemented `117-results-column-any-not-in-values-cte-and-row-yaml-copy` (`M71`) on
`feat/m71-results-column-any-not-in-values-cte-and-row-yaml-copy`:

- Extracted shared `collect_distinct_sql_literals` helper and implemented
  `build_column_any_clause`, `build_column_not_in_list`, and `build_row_yaml`
  in `src/query/copy_sql.rs` (+ `src/query/copy_sql/tests.rs`), enforcing
  NUL/empty refusal, identifier quoting, single-quote escaping, YAML 1.2
  keyword/number/special-char quoting, deduplication, and `MAX_COPY_SQL_BYTES`.
- Extracted `ColumnCollectionSqlKind` / `insert_column_collection_sql` helper in
  `src/app/update.rs` and wired `Action::{InsertColumnAnyClause,
  InsertColumnNotInList, CopyTableValuesCte, CopyRowAsYaml}`
  (`insert-column-any-clause`, `insert-column-not-in-list`,
  `copy-table-values-cte`, `copy-row-yaml`) and
  `CopyKind::{TableValuesCte, RowYaml}` across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/ui/review.rs` (+ `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `results_column_any_not_in_values_cte_and_row_yaml_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of `= ANY`,
  `NOT IN`, and `WITH sample (VALUES ...)` CTE plus live row YAML output against
  disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::copy_sql::tests`
  (17), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `results_column_any_not_in_values_cte_and_row_yaml_work_cleanly` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `results_column_any_not_in_values_cte_and_row_yaml_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,151 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Object Indexes, Vacuum Status, Columns & Column Length Stats SQL (`116`, M70) - 14 December 2026

Implemented `116-object-indexes-vacuum-status-columns-and-column-length-stats-sql` (`M70`) on
`feat/m70-object-indexes-vacuum-status-columns-and-column-length-stats-sql`:

- Implemented `build_table_indexes_sql`, `build_table_vacuum_status_sql`,
  `build_table_columns_sql`, and `build_column_length_stats_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`), enforcing
  table/column identifier validation, quoting, single-quote regclass escaping,
  partitioned-index `LEFT JOIN pg_am`, and `MAX_OBJECT_SQL_BYTES`.
- Wired `Action::{ObjectTableIndexes, ObjectTableVacuumStatus,
  ObjectTableColumns, ObjectColumnLengthStats}` (`object-table-indexes`,
  `object-table-vacuum-status`, `object-table-columns`,
  `object-column-length-stats`) and `ObjectQuickSqlKind::{TableIndexes,
  TableVacuumStatus, TableColumns, ColumnLengthStats}` across
  `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs` (+ `src/app/discovery/tests.rs` and
  `src/app/update/tests.rs`), drafting quoted non-executing SQL as one
  undoable edit.
- Added live PostgreSQL integration test
  `object_indexes_vacuum_columns_and_length_stats_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of index
  definitions, `pg_stat_user_tables` vacuum/XID age status, `pg_attribute`
  metadata/comments, and column text length/empty-string distributions against
  disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::object_sql::tests`
  (23), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `object_indexes_vacuum_columns_and_length_stats_draft_sql_offline` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `object_indexes_vacuum_columns_and_length_stats_sql_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,148 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Query Plan CTE, Bitmap & Aggregate Jumps + CSV Copy (`115`, M69) - 14 December 2026

Implemented `115-plan-cte-bitmap-aggregate-jumps-and-csv-copy` (`M69`) on
`feat/m69-plan-cte-bitmap-aggregate-jumps-and-csv-copy`:

- Retained `"Exact Heap Blocks"` and `"Lossy Heap Blocks"` in `DISPLAY_FACTS`,
  added `PlanNode::{is_cte_node, is_bitmap_scan, is_aggregate_node}` and
  `PlanDocument::{cte_node_paths, bitmap_scan_paths, aggregate_node_paths,
  render_csv}`, updated `render_markdown` and `render_json` counts, and added
  `PlanView::jump_to_next_{cte,bitmap_scan,aggregate}` in `src/query/plan.rs`
  and `src/app/plan.rs` (+ `src/query/plan/tests.rs` and
  `src/app/plan/tests.rs`).
- Wired `Action::{PlanJumpCte, PlanJumpBitmapScan, PlanJumpAggregate,
  CopyPlanCsv}` (`plan-jump-cte`, `plan-jump-bitmap-scan`,
  `plan-jump-aggregate`, `copy-plan-csv`) and `CopyKind::PlanCsv` across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`, and
  `src/app/update/tests.rs`) with opt-in OSC 52 confirmation review and stale
  generation/node-count checks.
- Added live PostgreSQL integration test
  `plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `CTE Scan`,
  `Bitmap Heap Scan` / `Bitmap Index Scan`, and `Aggregate` detection, jumps,
  and CSV output against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::plan::tests`
  (13), `app::plan::tests` (9), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_cleanly` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `plan_cte_bitmap_aggregate_jumps_and_csv_copy_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,145 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Live Session Materialize, Memoize, Incremental Sort & Join Collapse Controls (`114`, M68) - 14 December 2026

Implemented `114-live-session-material-memoize-incremental-sort-and-join-collapse-controls` (`M68`) on
`feat/m68-live-session-material-memoize-incremental-sort-and-join-collapse-controls`:

- Added `MIN_JOIN_COLLAPSE_LIMIT` (`1`) / `MAX_JOIN_COLLAPSE_LIMIT` (`1000`),
  extracted shared `parse_pg_uint_guc_input`, refactored
  `parse_parallel_workers_input`, implemented `parse_join_collapse_limit_input`,
  and extended `SessionPlannerGuc` with `EnableMaterial`, `EnableMemoize`,
  `EnableIncrementalSort`, and `JoinCollapseLimit` in `src/connection/target.rs`
  and `src/connection/mod.rs` (+ `src/connection/target/tests.rs`).
- Wired `Action::{SetEnableMaterial, SetEnableMemoize, SetEnableIncrementalSort,
  SetJoinCollapseLimit}` (`set-enable-material`, `set-enable-memoize`,
  `set-enable-incremental-sort`, `set-join-collapse-limit`), `Model` fields
  (`session_enable_material`, `session_enable_memoize`,
  `session_enable_incremental_sort`, `session_join_collapse_limit`), prompt
  hints, and **Connection details** rows (`overlay_box` height `54`) across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `session_material_memoize_incremental_sort_and_join_collapse_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `pg_catalog.set_config` /
  `RESET` + `SHOW` read-back and `DiagnosticKind::Usage` bounds rejection
  against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `connection::target::tests` (40), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::layout::tests` (150),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `session_material_memoize_incremental_sort_and_join_collapse_controls_work_cleanly`
  (1), `documentation_matches_the_build` (26), `workflow_contract` (24), and
  live PostgreSQL 18.7
  `session_material_memoize_incremental_sort_and_join_collapse_controls_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,141 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Statement EXISTS, Temp View, Materialized CTE & FOR UPDATE Toggle (`113`, M67) - 14 December 2026

Implemented `113-statement-exists-temp-view-materialized-cte-and-for-update` (`M67`) on
`feat/m67-statement-exists-temp-view-materialized-cte-and-for-update`:

- Extended `StatementOpError` (`NotWrappableInExists`, `NotWrappableInTempView`,
  `NotWrappableInMaterializedCte`, `NotForUpdateToggleable`, `ComplexLockClause`)
  and `WrapKind` (`Exists`, `TempView`, `MaterializedCte`), and implemented
  `wrap_statement_in_exists_at`, `wrap_statement_in_temp_view_at`,
  `wrap_statement_in_materialized_cte_at`, and `toggle_statement_for_update_at`
  in `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`)
  preserving comments, CRLF line endings, and sibling statements, stripping
  simple `FOR UPDATE` / `NOWAIT` / `SKIP LOCKED` clauses, and refusing
  non-query statements or targeted / shared lock clauses (`FOR SHARE`,
  `FOR UPDATE OF ...`).
- Wired `Action::{WrapStatementInExists, WrapStatementInTempView,
  WrapStatementInMaterializedCte, ToggleStatementForUpdate}`
  (`wrap-statement-in-exists`, `wrap-statement-in-temp-view`,
  `wrap-statement-in-materialized-cte`, `toggle-statement-for-update`) and
  matching `StatementTransformKind` variants across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`
  (+ `src/app/discovery/tests.rs` and `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `statement_exists_temp_view_materialized_cte_and_for_update_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of `EXISTS`,
  `CREATE OR REPLACE TEMP VIEW tmp_view`, `WITH base AS MATERIALIZED`, and
  `FOR UPDATE SKIP LOCKED` against disposable PostgreSQL 18.7.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::statement_ops::tests`
  (14), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `statement_exists_temp_view_materialized_cte_and_for_update_work_offline` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `statement_exists_temp_view_materialized_cte_and_for_update_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,138 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Results Row DELETE/UPSERT, Distinct Column & Row TSV Copy (`112`, M66) - 14 December 2026

Implemented `112-results-row-delete-upsert-tsv-and-distinct-column-copy` (`M66`) on
`feat/m66-results-row-delete-upsert-tsv-and-distinct-column-copy`:

- Added `build_row_delete_sql`, `build_row_upsert_sql`,
  `build_column_distinct_values`, and `build_row_tsv` in `src/query/copy_sql.rs`
  (+ `src/query/copy_sql/tests.rs`), enforcing NUL refusal, identifier quoting,
  single-quote escaping, TSV tab/CR/LF sanitization, encounter-order
  deduplication, and `MAX_COPY_SQL_BYTES`.
- Extracted shared `insert_row_keyed_sql` helper in `src/app/update.rs` and
  wired `Action::{InsertRowDeleteSql, InsertRowUpsertSql,
  CopyColumnDistinctValues, CopyRowAsTsv}` (`insert-row-delete-sql`,
  `insert-row-upsert-sql`, `copy-column-distinct-values`, `copy-row-tsv`) and
  `CopyKind::{RowTsv, ColumnDistinctValues}` across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/ui/review.rs` (+ `src/app/discovery/tests.rs`, `src/ui/review/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `results_row_delete_upsert_tsv_and_distinct_column_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of `ON CONFLICT`
  upsert, keyed `DELETE`, deduplicated column copy, and sanitized row TSV.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::copy_sql::tests`
  (16), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `results_row_delete_upsert_tsv_and_distinct_column_copy_work_cleanly` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `results_row_delete_upsert_tsv_and_distinct_column_copy_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,134 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Object Tree Foreign Keys, Table Options, TOAST & Column Min/Max SQL (`111`, M65) - 14 December 2026

Implemented `111-object-foreign-keys-table-options-toast-and-column-minmax-sql`
(`M65`) on
`feat/m65-object-foreign-keys-table-options-toast-and-column-minmax-sql`:

- Added `build_table_foreign_keys_sql`, `build_table_options_sql`,
  `build_table_toast_sql`, and `build_column_minmax_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`), enforcing
  identifier validation/quoting, single-quote `regclass` escaping, and
  `MAX_OBJECT_SQL_BYTES`.
- Wired `Action::{ObjectTableForeignKeys, ObjectTableOptions,
  ObjectTableToast, ObjectColumnMinMax}` (`object-table-foreign-keys`,
  `object-table-options`, `object-table-toast`, `object-column-minmax`) and
  `ObjectQuickSqlKind::{TableForeignKeys, TableOptions, TableToast,
  ColumnMinMax}` across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, drafting non-executing SQL
  as one atomic undo step without executing queries (+
  `src/app/discovery/tests.rs`, `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `object_foreign_keys_table_options_toast_and_column_minmax_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of incoming/outgoing
  FKs, `reloptions`/`fillfactor`, `pg_toast_*` size/pages lookup, and column
  `min`/`max`/`count(DISTINCT ...)` metrics.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::object_sql::tests`
  (22), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `object_foreign_keys_options_toast_and_column_minmax_draft_sql_offline` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `object_foreign_keys_table_options_toast_and_column_minmax_sql_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,132 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Query Plan Sort, Hash & Buffer Read Jumps + JSON Copy (`110`, M64) - 14 December 2026

Implemented `110-plan-sort-hash-buffer-read-jumps-and-json-copy` (`M64`) on
`feat/m64-plan-sort-hash-buffer-read-jumps-and-json-copy`:

- Added `"Local Read Blocks"`, `"Shared Read Blocks"`, `"HashAgg Batches"`, and
  `"Strategy"` to `DISPLAY_FACTS`, implemented `PlanNode::{is_sort_node,
  is_hash_node, has_buffer_reads}` (recognizing real PostgreSQL JSON `EXPLAIN`
  `"Aggregate"` + `"Strategy": "Hashed"` / `"HashAgg Batches"` as well as `Hash`
  / `Hash Join` / `HashAggregate`), added `PlanDocument::{sort_node_paths,
  hash_node_paths, buffer_read_paths, render_json}`, and included positive
  `sorts`/`hashes`/`buffer_reads` counts in `PlanDocument::render_markdown` in
  `src/query/plan.rs` (+ `src/query/plan/tests.rs`).
- Added `PlanView::{jump_to_next_sort, jump_to_next_hash,
  jump_to_next_buffer_read}` in `src/app/plan.rs` (+ `src/app/plan/tests.rs`),
  and wired `Action::{PlanJumpSort, PlanJumpHash, PlanJumpBufferRead,
  CopyPlanJson}` (`plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`,
  `copy-plan-json`) and `CopyKind::PlanJson` across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`,
  `src/ui/review.rs`, and `src/app/update.rs` (+ `src/app/discovery/tests.rs`,
  `src/ui/review/tests.rs`, `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `plan_sort_hash_buffer_read_jumps_and_json_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `EXPLAIN (ANALYZE, BUFFERS,
  FORMAT JSON)` external sort spill/buffer-read and hashed aggregate jumps plus
  structured `render_json` output.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::plan::tests`
  (12), `app::plan::tests` (8), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `plan_sort_hash_buffer_read_jumps_and_json_copy_work_offline` (1),
  `documentation_matches_the_build` (26), `workflow_contract` (24), and live
  PostgreSQL 18.7
  `plan_sort_hash_buffer_read_jumps_and_json_copy_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,129 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Live session index-only scan, sort, hash agg, and seq cost controls (`109`, M63) - 14 December 2026

Implemented `109-live-session-indexonlyscan-sort-hashagg-and-seq-cost-controls`
(`M63`) on
`feat/m63-live-session-indexonlyscan-sort-hashagg-and-seq-cost-controls`:

- Added `MIN_SEQ_PAGE_COST`, `MAX_SEQ_PAGE_COST`, shared helper
  `parse_pg_cost_guc_input`, `parse_seq_page_cost_input`, and
  `SessionPlannerGuc::{EnableIndexonlyscan, EnableSort, EnableHashagg,
  SeqPageCost}` in `src/connection/target.rs` (+ `src/connection/mod.rs` and
  `src/connection/target/tests.rs`).
- Wired `Action::{SetEnableIndexonlyscan, SetEnableSort, SetEnableHashagg,
  SetSeqPageCost}` (`set-enable-indexonlyscan`, `set-enable-sort`,
  `set-enable-hashagg`, `set-seq-page-cost`), `NamePrompt::for_planner_guc`,
  `Model` session fields (`session_enable_indexonlyscan`, `session_enable_sort`,
  `session_enable_hashagg`, `session_seq_page_cost`), **Connection details**
  overlay rows (overlay height raised to `(96, 48)`), discovery/keymap entries,
  and reducer dispatch/reset/tests across `src/app/` and `src/ui/` (+
  `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `session_indexonlyscan_sort_hashagg_and_seq_cost_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying `pg_catalog.set_config`/`RESET` +
  `SHOW` read-back and `DiagnosticKind::Usage` refusal of invalid inputs.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `connection::target::tests` (39), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::layout::tests` (150),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `session_indexonlyscan_sort_hashagg_and_seq_cost_prompts_emit_effects_and_clear_on_disconnect`
  (1), `documentation_matches_the_build` (26), `workflow_contract` (24), and
  live PostgreSQL 18.7
  `session_indexonlyscan_sort_hashagg_and_seq_cost_controls_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,125 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Statement DISTINCT/RETURNING toggles, jsonb_agg wrap, and DO block wrap (`108`, M62) - 14 December 2026

Implemented `108-statement-distinct-returning-json-agg-and-do-block` (`M62`) on
`feat/m62-statement-distinct-returning-json-agg-and-do-block`:

- Extended `StatementOpError` and `WrapKind` and implemented
  `toggle_statement_distinct_at`, `toggle_statement_returning_at`,
  `wrap_statement_in_json_agg_at`, and `wrap_statement_in_do_block_at` in
  `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`), handling
  `SELECT ALL` replacement, `DISTINCT ON` refusal, custom `RETURNING` refusal,
  collision-safe dollar-quote tags (`$$`, `$do$`, `$do_1$`, ...), and trailing
  `--` comments before inner `;`.
- Wired `Action::{ToggleStatementDistinct, ToggleStatementReturning,
  WrapStatementInJsonAgg, WrapStatementInDoBlock}`
  (`toggle-statement-distinct`, `toggle-statement-returning`,
  `wrap-statement-in-json-agg`, `wrap-statement-in-do-block`) and
  `StatementTransformKind` variants across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`, with
  discovery and reducer tests (`src/app/discovery/tests.rs`,
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `statement_distinct_returning_json_agg_and_do_block_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of `SELECT
  DISTINCT`, `INSERT ... RETURNING *`, `COALESCE(jsonb_agg(to_jsonb(sub)),
  '[]'::jsonb)`, and `DO $$ BEGIN ... END $$`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::statement_ops::tests` (12), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `statement_distinct_returning_json_agg_and_do_block_work_offline_as_single_undo`
  (1), and live PostgreSQL 18.7
  `statement_distinct_returning_json_agg_and_do_block_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,123 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Results NDJSON, multi-row INSERT, ARRAY literal, and row UPDATE SQL (`107`, M61) - 14 December 2026

Implemented
`107-results-ndjson-table-insert-array-literal-and-row-update-sql` (`M61`) on
`feat/m61-results-ndjson-table-insert-array-literal-and-row-update-sql`:

- Extracted shared `format_sql_target` and implemented `build_table_ndjson`,
  `build_table_insert_sql`, `build_column_array_literal`, and
  `build_row_update_sql` in `src/query/copy_sql.rs` (+
  `src/query/copy_sql/tests.rs`), enforcing NUL-byte refusal, escaping,
  deduplication, and `MAX_COPY_SQL_BYTES`.
- Wired `Action::{CopyTableAsNdjson, CopyTableAsInsertSql,
  InsertColumnArrayLiteral, InsertRowUpdateSql}` (`copy-table-ndjson`,
  `copy-table-insert-sql`, `insert-column-array-literal`,
  `insert-row-update-sql`) and `CopyKind::{TableNdjson, TableInsertSql}` across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with
  discovery, review, and reducer tests (`src/app/discovery/tests.rs`,
  `src/ui/review/tests.rs`, `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `results_ndjson_table_insert_array_literal_and_row_update_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution of multi-row
  `INSERT`, `= ANY (ARRAY[...])`, single-row `UPDATE`, and valid NDJSON rows.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::copy_sql::tests`
  (16), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `results_ndjson_table_insert_array_literal_and_row_update_work_cleanly` (1),
  `guided_commands_contract` (51), and live PostgreSQL 18.7
  `results_ndjson_table_insert_array_literal_and_row_update_sql_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,120 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Object Tree grants, I/O stats, partitions, and column stats SQL (`106`, M60) - 14 December 2026

Implemented `106-object-grants-io-partitions-and-column-stats-sql` (`M60`) on
`feat/m60-object-grants-io-partitions-and-column-stats-sql`:

- Added `build_table_grants_sql`, `build_table_io_stats_sql`,
  `build_table_partitions_sql`, and `build_column_stats_sql` in
  `src/query/object_sql.rs` (+ `src/query/object_sql/tests.rs`), enforcing
  identifier validation, string/regclass escaping, and `MAX_OBJECT_SQL_BYTES`.
- Wired `Action::{ObjectTableGrants, ObjectTableIoStats, ObjectTablePartitions,
  ObjectColumnStats}` (`object-table-grants`, `object-table-io-stats`,
  `object-table-partitions`, `object-column-stats`) and `ObjectQuickSqlKind`
  variants across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, with discovery and reducer
  tests (`src/app/discovery/tests.rs`, `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `object_grants_io_partitions_and_column_stats_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live execution against a
  partitioned table, child partitions, explicit `PUBLIC` grant, and `ANALYZE`d
  `pg_stats` rows.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::object_sql::tests` (21), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `object_grants_io_partitions_and_column_stats_draft_offline_as_single_undo`
  (1), and live PostgreSQL 18.7
  `object_grants_io_partitions_and_column_stats_sql_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,117 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Query plan Nested Loop, index scan, parallel jumps, and Markdown copy (`105`, M59) - 14 December 2026

Implemented `105-plan-nested-loop-index-parallel-jumps-and-markdown-copy`
(`M59`) on
`feat/m59-plan-nested-loop-index-parallel-jumps-and-markdown-copy`:

- Added `PlanNode::{is_nested_loop, is_index_scan, is_parallel_node}` and
  `PlanDocument::{nested_loop_paths, index_scan_paths, parallel_node_paths,
  render_markdown}` in `src/query/plan.rs` (+ `src/query/plan/tests.rs`),
  sanitizing cells (`sanitize_for_display`, `\|`, folded CR/LF) and enforcing
  `MAX_PLAN_JSON_BYTES`.
- Added `PlanView::{jump_to_next_nested_loop, jump_to_next_index_scan,
  jump_to_next_parallel}` in `src/app/plan.rs` (+ `src/app/plan/tests.rs`).
- Wired `Action::{PlanJumpNestedLoop, PlanJumpIndexScan, PlanJumpParallel,
  CopyPlanMarkdown}` (`plan-jump-nested-loop`, `plan-jump-index-scan`,
  `plan-jump-parallel`, `copy-plan-markdown`) and `CopyKind::PlanMarkdown`
  across `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with
  discovery, review, and reducer tests (`src/app/discovery/tests.rs`,
  `src/ui/review/tests.rs`, `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `interactive_plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `EXPLAIN ANALYZE` Nested
  Loop + index scan plans, live parallel `Gather` plans, local jumps, and
  Markdown table output.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::plan::tests`
  (11), `app::plan::tests` (7), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_offline` (1),
  and live PostgreSQL 18.7
  `interactive_plan_nested_loop_index_parallel_jumps_and_markdown_copy_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,114 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Live session bitmap scan, merge join, and memory controls (`104`, M58) - 14 December 2026

Implemented `104-live-session-bitmapscan-mergejoin-and-memory-controls` (`M58`)
on `feat/m58-live-session-bitmapscan-mergejoin-and-memory-controls`:

- Added `MIN_MAINTENANCE_WORK_MEM_KB`, `MAX_MAINTENANCE_WORK_MEM_KB`,
  `MIN_EFFECTIVE_CACHE_SIZE_KB`, `MAX_EFFECTIVE_CACHE_SIZE_KB`, shared
  `parse_pg_memory_guc_input`, `parse_maintenance_work_mem_input`,
  `parse_effective_cache_size_input`, and
  `SessionPlannerGuc::{EnableBitmapscan, EnableMergejoin, MaintenanceWorkMem,
  EffectiveCacheSize}` in `src/connection/target.rs` (re-exported in
  `src/connection/mod.rs`, unit tests in `src/connection/target/tests.rs`).
- Wired `Action::{SetEnableBitmapscan, SetEnableMergejoin,
  SetMaintenanceWorkMem, SetEffectiveCacheSize}` (`set-enable-bitmapscan`,
  `set-enable-mergejoin`, `set-maintenance-work-mem`,
  `set-effective-cache-size`), `Model` fields
  (`session_enable_bitmapscan`, `session_enable_mergejoin`,
  `session_maintenance_work_mem`, `session_effective_cache_size`),
  `NamePrompt::for_planner_guc`, keymap/discovery registration, reducer
  dispatch/pool-swap/disconnect reset, and conditional `Maint work_mem`,
  `Effective cache`, `Bitmap scan`, and `Merge join` rows in **Connection
  details** (`src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/widgets/palette.rs`, `src/app/update.rs`, plus
  tests in `src/app/discovery/tests.rs`, `src/ui/layout/tests.rs`, and
  `src/app/update/tests.rs`).
- Added live PostgreSQL integration test
  `interactive_session_bitmapscan_mergejoin_and_memory_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live parameterized
  `pg_catalog.set_config`/`RESET` and `SHOW` read-back plus invalid-input
  refusals.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `connection::target::tests` (39), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::layout::tests` (150),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `session_bitmapscan_mergejoin_and_memory_prompts_emit_effects_and_reset_cleanly`
  (1), and live PostgreSQL 18.7
  `interactive_session_bitmapscan_mergejoin_and_memory_controls_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,110 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Statement EXPLAIN toggle, subquery/temp-table wrap, and delete (`103`, M57) - 14 December 2026

Implemented `103-statement-explain-subquery-temp-table-and-delete` (`M57`) on
`feat/m57-statement-explain-subquery-temp-table-and-delete`:

- Extended `StatementOpError` (`NotExplainable`, `NotWrappableInSubquery`,
  `NotWrappableInTempTable`) and `WrapKind` (`Subquery`, `TempTable`), and
  implemented `toggle_statement_explain_at`, `wrap_statement_in_subquery_at`,
  `wrap_statement_in_temp_table_at`, and `delete_statement_at` in
  `src/query/statement_ops.rs` (+ `src/query/statement_ops/tests.rs`).
- Wired `Action::{ToggleStatementExplain, WrapStatementInSubquery,
  WrapStatementInTempTable, DeleteStatement}` (`toggle-statement-explain`,
  `wrap-statement-in-subquery`, `wrap-statement-in-temp-table`,
  `delete-statement`) and `StatementTransformKind` variants across
  `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs`, with discovery and reducer tests.
- Added live PostgreSQL integration test
  `statement_explain_subquery_temp_table_and_delete_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `EXPLAIN (ANALYZE, BUFFERS)`
  execution and stripping, subquery wrapping, and `CREATE TEMP TABLE tmp_result
  AS ...` round-trip verification.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::statement_ops::tests` (11), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `statement_explain_subquery_temp_table_and_delete_work_offline_as_single_undo`
  (1), and live PostgreSQL 18.7
  `statement_explain_subquery_temp_table_and_delete_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,108 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Results TSV, row WHERE, JSONB literal, and IN-list copy (`102`, M56) - 14 December 2026

Implemented `102-results-tsv-row-where-jsonb-literal-and-in-list-copy` (`M56`)
on `feat/m56-results-tsv-row-where-jsonb-literal-and-in-list-copy`:

- Added `format_tsv_field`, `build_table_tsv`, `build_row_where_clause`, and
  `build_row_jsonb_literal` in `src/query/copy_sql.rs` (+
  `src/query/copy_sql/tests.rs`).
- Wired `Action::{CopyTableAsTsv, InsertRowWhereClause, InsertRowJsonbLiteral,
  CopyColumnInList}` (`copy-table-tsv`, `insert-row-where-clause`,
  `insert-row-jsonb-literal`, `copy-column-in-list`) and
  `CopyKind::{TableTsv, ColumnInList}` across `src/app/message.rs`,
  `src/app/model.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`,
  `src/ui/review.rs`, and `src/app/update.rs` (sharing
  `insert_visible_row_sql`), with discovery, review, and reducer tests.
- Added live PostgreSQL integration test
  `results_tsv_row_where_jsonb_literal_and_in_list_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying TSV tab/newline sanitization,
  live composite `WHERE` (`= ... AND ... IS NULL`), `::jsonb` round-trip
  extraction, and deduplicated `IN (...)` predicate execution.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::copy_sql::tests`
  (15), `app::discovery::tests` (36), `ui::keymap::tests` (38),
  `ui::review::tests` (12),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1),
  `results_tsv_row_where_jsonb_literal_and_in_list_copy_work_cleanly` (1), and
  live PostgreSQL 18.7
  `results_tsv_row_where_jsonb_literal_and_in_list_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,105 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Object constraints, triggers, policies, and vacuum SQL (`101`, M55) - 14 December 2026

Implemented `101-object-constraints-triggers-policies-and-vacuum-sql` (`M55`) on
`feat/m55-object-constraints-triggers-policies-and-vacuum-sql`:

- Added `is_table_relation`, `is_trigger_relation`,
  `build_table_constraints_sql`, `build_table_triggers_sql`,
  `build_table_policies_sql`, and `build_vacuum_template_sql` (sharing
  `regclass_literal`) in `src/query/object_sql.rs` (+
  `src/query/object_sql/tests.rs`).
- Wired `Action::{ObjectTableConstraints, ObjectTableTriggers,
  ObjectTablePolicies, ObjectVacuumTemplate}` (`object-table-constraints`,
  `object-table-triggers`, `object-table-policies`, `object-vacuum-template`)
  and `ObjectQuickSqlKind::{TableConstraints, TableTriggers, TablePolicies,
  VacuumTemplate}` across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, with discovery and reducer
  tests.
- Added live PostgreSQL integration test
  `object_constraints_triggers_policies_and_vacuum_sql_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `PRIMARY KEY`/`CHECK`
  constraints, `pg_trigger` trigger discovery, `pg_policies` RLS policy
  discovery, and `VACUUM (VERBOSE, ANALYZE)`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::object_sql::tests` (20), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `object_constraints_triggers_policies_and_vacuum_draft_offline_as_single_undo`
  (1), and live PostgreSQL 18.7
  `object_constraints_triggers_policies_and_vacuum_sql_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,102 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Query Plan scan, spill, and filter jumps plus node copy (`100`, M54) - 14 December 2026

Implemented `100-plan-scan-spill-filter-jumps-and-node-copy` (`M54`) on
`feat/m54-plan-scan-spill-filter-jumps-and-node-copy`:

- Retained `"Hash Batches"`, `"Sort Method"`, `"Sort Space Type"`, and `"Sort
  Space Used"` in `DISPLAY_FACTS`, added `PlanNode::{is_seq_scan,
  has_disk_spill, filter_removed_rows, has_filter_discards}`, and added
  `PlanDocument::{seq_scan_paths, disk_spill_paths, filter_discard_paths,
  render_node_detail}` in `src/query/plan.rs` (+ `src/query/plan/tests.rs`).
- Added `PlanView::{jump_to_next_seq_scan, jump_to_next_disk_spill,
  jump_to_next_filter_discard, selected_preorder_index}` sharing
  `jump_to_next_in` in `src/app/plan.rs` (+ `src/app/plan/tests.rs`).
- Wired `Action::{PlanJumpSeqScan, PlanJumpDiskSpill, PlanJumpFilterDiscard,
  CopyPlanNode}` (`plan-jump-seq-scan`, `plan-jump-disk-spill`,
  `plan-jump-filter-discard`, `copy-plan-node`) and `CopyKind::PlanNode` across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with
  discovery, review, and reducer tests.
- Added live PostgreSQL integration test
  `interactive_plan_scan_spill_filter_jumps_and_node_copy_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying live `Seq Scan`, `Rows Removed by
  Filter`, and `work_mem = '64kB'` disk sort (`Sort Space Type: Disk`) plan
  detection and node detail rendering.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::plan::tests`
  (10), `app::plan::tests` (6), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::review::tests`,
  `plan_scan_spill_filter_jumps_and_node_copy_work_locally` (1), and live
  PostgreSQL 18.7
  `interactive_plan_scan_spill_filter_jumps_and_node_copy_work_against_live_postgresql`
  (1) passed; full `cargo --locked xtask verify` passed **3,099 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped);
  `cargo --locked xtask security` passed **7 of 8 gates** (`cargo-deny`
  skipped locally because not on `PATH`).

## Live session index scan, join, and random page cost controls (`099`, M53) - 14 December 2026

Implemented `099-live-session-indexscan-join-and-cost-controls` (`M53`) on
`feat/m53-live-session-indexscan-join-and-cost-controls`:

- Added `MIN_RANDOM_PAGE_COST = 0.1`, `MAX_RANDOM_PAGE_COST = 100.0`,
  `parse_random_page_cost_input`, and `SessionPlannerGuc::{EnableIndexscan,
  EnableHashjoin, EnableNestloop, RandomPageCost}` in `src/connection/target.rs`
  (+ re-exports in `src/connection/mod.rs` and sidecar
  `src/connection/target/tests.rs`).
- Added live PostgreSQL integration test
  `interactive_session_indexscan_join_and_cost_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying `pg_catalog.set_config`/`RESET`
  and `SHOW` read-back under `user_sql_gate` plus out-of-range refusals.
- Wired `Action::{SetEnableIndexscan, SetEnableHashjoin, SetEnableNestloop,
  SetRandomPageCost}` (`set-enable-indexscan`, `set-enable-hashjoin`,
  `set-enable-nestloop`, `set-random-page-cost`), `Model` fields, and
  warning-highlighted `Index scan`, `Hash join`, `Nested loop`, and
  `Random page cost` rows inside **Connection details** (`render_connection_details`
  with preferred overlay height `40` in `src/ui/widgets/palette.rs`) across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, with discovery, layout, and
  reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `connection::target::tests` (39), `app::discovery::tests` (36),
  `ui::keymap::tests` (38), `ui::layout::tests` (150),
  `session_indexscan_join_and_cost_prompts_emit_effects_and_reset_cleanly`
  (1), and `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal`
  (1) passed; full `cargo --locked xtask verify` passed **3,095 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS
  `interactive_session_indexscan_join_and_cost_controls_work_against_live_postgresql`
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped); `cargo --locked
  xtask security` passed **7 of 8 gates** (`cargo-deny` skipped locally because
  not on `PATH`).

## Object Tree controls, duplicate values, active locks, and CREATE INDEX SQL (`098`, M52) - 14 December 2026

Implemented `098-object-tree-controls-duplicates-locks-and-index-sql` (`M52`) on
`feat/m52-object-tree-controls-duplicates-locks-and-index-sql`:

- Added `ObjectTree::{has_expanded_nodes, collapse_all, clear_filter}` in
  `src/app/tree.rs` (+ sidecar `src/app/tree/tests.rs`), collapsing expanded
  branches cleanly with root focus preservation and clearing `/` filters while
  keeping the selected node or its closest visible ancestor focused.
- Added `build_column_duplicates_sql`, `build_table_locks_sql`, and
  `build_create_index_template_sql` in `src/query/object_sql.rs` (+ sidecar
  `src/query/object_sql/tests.rs`), enforcing 63-byte PostgreSQL index name
  bounds, omitting `CONCURRENTLY` for partitioned parent tables, and
  escaping identifiers/regclass literals cleanly within 1 MiB.
- Added live PostgreSQL integration test
  `object_duplicates_locks_and_create_index_sql_execute_cleanly_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying duplicate queries, `pg_locks`
  joins, `CREATE INDEX CONCURRENTLY`, and partitioned `CREATE INDEX` end to end.
- Wired `Action::{ObjectCollapseAll, ClearObjectFilter, ObjectColumnDuplicates,
  ObjectTableLocks, ObjectCreateIndexTemplate}` (`object-collapse-all`,
  `clear-object-filter`, `object-column-duplicates`, `object-table-locks`,
  `object-create-index-template`) across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`, with
  discovery and single-undo reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `app::tree::tests` (18),
  `query::object_sql::tests` (19), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `object_collapse_clear_filter_duplicates_locks_and_create_index_work_offline`
  (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,093 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS
  `object_duplicates_locks_and_create_index_sql_execute_cleanly_against_live_postgresql`
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped); `cargo --locked
  xtask security` passed **7 of 8 gates** (`cargo-deny` skipped locally because
  not on `PATH`).

## Statement LIMIT toggle, transaction wrap, comment strip, and minify (`097`, M51) - 14 December 2026

Implemented `097-statement-limit-tx-wrap-strip-comments-and-minify` (`M51`) on
`feat/m51-statement-limit-tx-wrap-strip-comments-and-minify`:

- Added `DEFAULT_STATEMENT_LIMIT = 100`, five `StatementOpError` refusal
  variants, `toggle_statement_limit_at`, `wrap_statement_in_transaction_at`,
  `strip_statement_comments_at`, and `minify_statement_at` in
  `src/query/statement_ops.rs` (+ sidecar `src/query/statement_ops/tests.rs`),
  reusing `src/query/statements.rs` quoting/comment lexers to isolate only the
  active statement under the cursor while preserving `'...'`, `E'...'`,
  `"..."`, and `$tag$...$tag$` literals and LF/CRLF line endings.
- Added live PostgreSQL integration test
  `statement_limit_tx_wrap_strip_comments_and_minify_execute_cleanly_against_live_postgresql`
  in `tests/postgres_integration.rs` verifying `LIMIT 100` toggling, zero-row
  `BEGIN; INSERT ...; ROLLBACK;`, comment stripping, and one-line minification.
- Wired `Action::{ToggleStatementLimit, WrapStatementInTransaction,
  StripStatementComments, MinifyStatement}` (`toggle-statement-limit`,
  `wrap-statement-in-transaction`, `strip-statement-comments`,
  `minify-statement`) and `StatementTransformKind` across `src/app/message.rs`,
  `src/ui/keymap.rs`, `src/app/discovery.rs`, and `src/app/update.rs`, with
  discovery and single-undo reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::statement_ops::tests` (10), `app::discovery::tests` (36),
  `ui::keymap::tests` (38),
  `statement_limit_tx_wrap_strip_comments_and_minify_execute_safely` (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,089 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS
  `statement_limit_tx_wrap_strip_comments_and_minify_execute_cleanly_against_live_postgresql`
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped); `cargo --locked
  xtask security` passed **7 of 8 gates** (`cargo-deny` skipped locally because
  not on `PATH`).

## Results filter SQL, ORDER BY, cell literal, and column stats copy (`096`, M50) - 14 December 2026

Implemented `096-results-filter-sql-order-by-literal-and-stats-copy` (`M50`) on
`feat/m50-results-filter-sql-order-by-literal-and-stats-copy`:

- Added `MAX_SQL_FILTER_ANY_COLUMNS = 64` and `build_filter_where_clause` in
  `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`),
  compiling active structured Results filters into quoted PostgreSQL `WHERE` SQL
  (`=`, `IS DISTINCT FROM`, `ILIKE ... ESCAPE '\'`, `IS NULL`/`IS NOT NULL`,
  `BETWEEN`, numeric comparisons, and disjoint multi-column terms) while
  refusing unknown explicit columns, truncated filters (`>16` terms / `>1024`
  bytes), `>64` unqualified columns, NUL bytes, and `>1 MiB` SQL.
- Added `build_cell_sql_literal` and `build_order_by_clause` in
  `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`) and
  promoted `format_quick_stat_number` alongside
  `ColumnQuickStats::render_summary` in `src/app/grid.rs` (+ sidecar
  `src/app/grid/tests.rs`, reused by `src/ui/widgets/results.rs`).
- Added live PostgreSQL integration test
  `results_filter_order_by_and_cell_literal_sql_execute_cleanly_against_live_postgresql`
  in `tests/postgres_integration.rs`.
- Wired `CopyKind::ColumnStats` and `Action::{InsertFilterWhereClause,
  InsertResultOrderBy, InsertCellSqlLiteral, CopyColumnStats}`
  (`insert-filter-where-clause`, `insert-result-order-by`,
  `insert-cell-sql-literal`, `copy-column-stats`) across
  `src/app/message.rs`, `src/app/model.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with
  single-undo, stale-filter invalidation, discovery, review, and reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `app::result_filter::tests` (10), `query::copy_sql::tests` (14),
  `app::grid::tests` (26), `app::discovery::tests` (36), `ui::review::tests`
  (12), `ui::keymap::tests` (38),
  `results_filter_sql_order_by_literal_and_stats_copy_execute_safely` (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,084 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS `results_filter_order_by_and_cell_literal_sql_execute_cleanly_against_live_postgresql`
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped); `cargo --locked
  xtask security` passed **7 of 8 gates** (`cargo-deny` skipped locally because
  not on `PATH`).

## Object Tree health stats, index usage, NULL check, and ANALYZE SQL (`095`, M49) - 13 December 2026

Implemented `095-object-stats-index-usage-null-check-and-analyze` (`M49`) on
`feat/m49-object-stats-index-usage-null-check-and-analyze`:

- Added `escape_sql_string`, `build_table_stats_sql`,
  `build_index_usage_sql`, `build_column_null_check_sql`, and
  `build_analyze_template_sql` in `src/query/object_sql.rs` (+ sidecar
  `src/query/object_sql/tests.rs`), enforcing `MAX_OBJECT_SQL_BYTES = 1 MiB`
  and safe single-quote / double-quote escaping.
- Added live PostgreSQL integration test
  `object_diagnostic_sql_builders_execute_cleanly_against_live_postgresql` in
  `tests/postgres_integration.rs` verifying `ANALYZE VERBOSE`, `pg_size_pretty`,
  `pg_stat_user_tables`, `pg_stat_user_indexes`, and column `null_pct` SQL
  execute cleanly end to end.
- Wired `Action::{ObjectTableStats, ObjectIndexUsage, ObjectColumnNullCheck,
  ObjectAnalyzeTemplate}` (`object-table-stats`, `object-index-usage`,
  `object-column-null-check`, `object-analyze-template`) across
  `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs`, with discovery and single-undo reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::object_sql::tests`
  (18), `app::discovery::tests` (35),
  `object_stats_index_usage_null_check_and_analyze_draft_sql_offline` (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,077 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS `object_diagnostic_sql_builders_execute_cleanly_against_live_postgresql`
  (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket suite skipped); `cargo --locked
  xtask security` passed **7 of 8 gates** (`cargo-deny` skipped locally because
  not on `PATH`).

## Query Plan Explorer navigation and summary copy (`094`, M48) - 13 December 2026

Implemented `094-query-plan-navigation-and-summary-copy` (`M48`) on
`feat/m48-query-plan-navigation-and-summary-copy`:

- Added `PlanDocument::{estimate_mismatch_paths, render_summary}` in
  `src/query/plan.rs` (+ sidecar `src/query/plan/tests.rs`), sanitizing server
  strings, marking `[hotspot]` and `[estimate mismatch]`, and enforcing
  `MAX_PLAN_JSON_BYTES = 1 MiB`.
- Added `PlanView::{jump_to_hotspot, jump_to_next_mismatch, expand_all,
  collapse_all}` in `src/app/plan.rs` (+ sidecar `src/app/plan/tests.rs`),
  expanding collapsed ancestors when jumping to bottleneck/mismatch nodes and
  keeping selection visible when collapsing nested branches.
- Wired `CopyKind::PlanSummary` and `Action::{PlanJumpHotspot,
  PlanJumpEstimateMismatch, PlanExpandAll, PlanCollapseAll, CopyPlanSummary}`
  across `src/app/model.rs`, `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `src/ui/review.rs`, and `src/app/update.rs`, with
  discovery, review, and reducer tests.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `query::plan::tests`
  (9), `app::plan::tests` (5), `app::discovery::tests` (35), `ui::review::tests`
  (12), `query_plan_navigation_and_summary_copy_work_locally` (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,074 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS integration suites (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket
  suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`).

## Live session JIT and planner diagnostic controls (`093`, M47) - 13 December 2026

Implemented `093-live-session-jit-and-planner-controls` (`M47`) on
`feat/m47-live-session-jit-and-planner-controls`:

- Added `MAX_PARALLEL_WORKERS_PER_GATHER = 64`, `SessionPlannerGuc::{Jit,
  EnableSeqscan, ParallelWorkers}`, `parse_pg_bool_guc_input`, and
  `parse_parallel_workers_input` in `src/connection/target.rs` (+ re-exports in
  `src/connection/mod.rs` and sidecar `src/connection/target/tests.rs`).
- Added `Session::set_planner_guc` in `src/postgres/session.rs` using
  parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW`
  read-back under `user_sql_gate`, plus live integration test
  `interactive_session_jit_and_planner_controls_work_against_live_postgresql`
  in `tests/postgres_integration.rs`.
- Wired `Action::{SetSessionJit, SetEnableSeqscan, SetParallelWorkers}`
  (`set-session-jit`, `set-enable-seqscan`, `set-parallel-workers`),
  `NamePurpose::SetPlannerGuc`, `Effect::SetPlannerGuc`,
  `Message::PlannerGucUpdated`, warning-highlighted `JIT` / `Seq scan` /
  `Parallel workers` rows in Connection details (`src/ui/widgets/palette.rs`),
  discovery/layout/reducer tests, and async execution in
  `src/cli/interactive.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `connection::target::tests` (39), `app::discovery::tests` (35),
  `session_jit_seqscan_and_parallel_workers_prompts_emit_effects_and_guard_generation`
  (1), `ui::layout::tests` (150),
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1), and
  live PG 18.7 `interactive_session_jit_and_planner_controls_work_against_live_postgresql`
  passed; full `cargo --locked xtask verify` passed **3,071 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS integration suites (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket
  suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`).

## Result column visibility controls and quoted projection SQL (`092`, M46) - 13 December 2026

Implemented `092-result-column-visibility-and-projection-sql` (`M46`) on
`feat/m46-result-column-visibility-and-projection-sql`:

- Added `GridCommand::{HideSelected, ShowAllColumns}` and
  `ResultGridState::show_all_columns` in `src/app/grid.rs` (+ sidecar
  `src/app/grid/tests.rs`), hiding the selected visible column while keeping at
  least one column shown and restoring all hidden columns without resetting
  sort order, column widths, or frozen-column settings.
- Added `build_quoted_column_name` and `build_quoted_column_list` in
  `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`) enforcing
  `MAX_COPY_SQL_BYTES = 1 MiB` and rejecting empty/NUL identifiers.
- Wired `Action::{HideResultColumn, ShowAllResultColumns,
  InsertResultColumnName, InsertVisibleColumnList}` (`hide-result-column`,
  `show-all-result-columns`, `insert-result-column-name`,
  `insert-visible-column-list`) across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, `grid_control_entries`, and `src/app/update.rs`, plus
  discovery/reducer tests in `src/app/discovery/tests.rs` and
  `src/app/update/tests.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `app::grid::tests`
  (25), `query::copy_sql::tests` (13), `app::discovery::tests` (35),
  `result_column_visibility_and_projection_sql_work_offline` (1),
  `grid_controls` (4), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,068 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS integration suites (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket
  suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`).

## Offline statement count wrap, keyword casing, and duplicate (`091`, M45) - 13 December 2026

Implemented `091-statement-count-wrap-case-and-duplicate` (`M45`) on
`feat/m45-statement-count-wrap-case-and-duplicate`:

- Added `StatementOpError::NotWrappableInCount`,
  `wrap_statement_in_count_at`, `uppercase_statement_keywords_at`,
  `lowercase_statement_keywords_at`, and `duplicate_statement_at` in
  `src/query/statement_ops.rs` (+ sidecar `src/query/statement_ops/tests.rs`),
  bounded to `MAX_STATEMENT_OP_BYTES = 1 MiB` and preserving leading comments,
  neighbor statements, LF/CRLF endings, string literals, quoted identifiers,
  comments, dot-qualified members, and `::` casts.
- Wired `Action::{WrapStatementInCount, UppercaseStatementKeywords,
  LowercaseStatementKeywords, DuplicateStatement}` (`wrap-statement-in-count`,
  `uppercase-statement-keywords`, `lowercase-statement-keywords`,
  `duplicate-statement`) across `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, plus discovery/reducer
  tests in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused
  `query::statement_ops::tests` (7), `app::discovery::tests` (34),
  `statement_count_wrap_case_and_duplicate_work_offline_as_single_undo` (1),
  and `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,064 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS integration suites (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket
  suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`).

## Object Tree latest-rows, column distribution/distinct, and relation-size SQL builders (`090`, M44) - 13 December 2026

Implemented `090-object-column-analytics-and-size-sql` (`M44`) on
`feat/m44-object-column-analytics-and-size-sql`:

- Added `ObjectTree::selected_column_with_parent` in `src/app/tree.rs` (+
  sidecar `src/app/tree/tests.rs`) so Objects selection on a child column row
  resolves both the parent `ObjectSummary` and the selected `ColumnInfo`.
- Added `is_sized_relation`, `build_select_latest_sql`,
  `build_column_distribution_sql`, `build_column_distinct_sql`, and
  `build_relation_size_sql` in `src/query/object_sql.rs` (+ sidecar
  `src/query/object_sql/tests.rs`), enforcing `MAX_OBJECT_SQL_COLUMNS = 200`,
  `MAX_OBJECT_SQL_BYTES = 1 MiB`, identifier/NUL validation, `ORDER BY`
  selected-column -> primary-key -> first-column preference for
  `object-select-latest`, and `'{}'::regclass` single-quote escaping for
  tables, partitioned tables, and materialized views.
- Wired `Action::{ObjectSelectLatest, ObjectColumnDistribution,
  ObjectColumnDistinct, ObjectTableSize}` (`object-select-latest`,
  `object-column-distribution`, `object-column-distinct`,
  `object-table-size`) through `src/app/message.rs`, `src/ui/keymap.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, plus discovery/reducer tests
  in `src/app/discovery/tests.rs` and `src/app/update/tests.rs`, without touching
  PostgreSQL or breaking `"Insert INSERT INTO"` Command Palette uniqueness.
- Synced `CHANGELOG.md`, `README.md`, `docs/design/keymap.md`,
  `docs/support/compatibility.md`, `docs/product/roadmap.md`, and
  `docs/product/agent-delivery-plan.md` with zero em/en dashes.
- Verification after edits: `cargo fmt --all`, focused `app::tree::tests`
  (17), `query::object_sql::tests` (17), `app::discovery::tests` (34),
  `object_column_analytics_and_size_actions_insert_quoted_sql_offline` (1), and
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal` (1)
  passed; full `cargo --locked xtask verify` passed **3,060 tests across 56
  test blocks** (0 failed, 0 ignored) including disposable PostgreSQL 18.7
  plain and TLS integration suites (`IGNATIUS_TEST_PG_SOCKET_URI` Unix socket
  suite skipped); `cargo --locked xtask security` passed **7 of 8 gates**
  (`cargo-deny` skipped locally because not on `PATH`).

## Composable result filters, cell exclude, and column NULL filters (`089`, M43) - 13 December 2026

- Extended `ColumnFilterOp` (`StartsWith`, `EndsWith`, `IsEmpty`,
  `IsNotEmpty`, `NumericRange`) and added `build_cell_exclude_expression`,
  `build_column_null_expression`, and `append_filter_term` in
  `src/app/result_filter.rs` (+ sidecar `src/app/result_filter/tests.rs`),
  distinguishing empty strings from SQL `NULL`, reporting unknown columns with
  explicit operators, and stacking filter terms idempotently within
  `MAX_FILTER_TERMS = 16` and `MAX_FILTER_LEN = 1024`.
- Wired `Action::{ExcludeBySelectedCell, FilterColumnNull,
  FilterColumnNotNull, ClearResultFilter}` (`exclude-by-cell`,
  `filter-column-null`, `filter-column-not-null`, `clear-result-filter`) across
  `src/app/message.rs`, `src/ui/keymap.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs`, preserving selected source row on clear without database
  or editor mutations.
- Focused checks: 8 `app::result_filter::tests`, 33 `app::discovery::tests`,
  `composable_cell_exclude_column_null_and_clear_filter_preserve_source_row`,
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal`,
  26 `documentation_matches_the_build` tests, and 24 `workflow_contract` tests
  passed.
- Full local suite: `cargo --locked xtask verify` passed (`3,056` tests across
  56 blocks: 0 failed, 0 ignored; plain TCP and verified TLS against disposable
  PostgreSQL 18.7; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset); `cargo --locked xtask security` passed
  7/8 gates (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`,
  `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`,
  `gitleaks`; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18 (plain, TLS, Unix socket), MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Live session ROLE and work_mem controls (`088`, M42) - 13 December 2026

- Added `MAX_ROLE_NAME_BYTES = 63`, `MIN_WORK_MEM_KB = 64`,
  `MAX_WORK_MEM_KB = 16 * 1024 * 1024`, `parse_role_name_input`, and
  `parse_work_mem_input` in `src/connection/target.rs` (+ sidecar
  `src/connection/target/tests.rs` and re-exports in `src/connection/mod.rs`),
  plus `Session::set_session_role` (`SET ROLE` / `RESET ROLE` + `SELECT
  current_user::text`) and `Session::set_work_mem`
  (`apply_session_guc_setting("work_mem", ...)`) under `user_sql_gate` in
  `src/postgres/session.rs`.
- Wired `Action::{SetSessionRole, SetWorkMem}` (`set-session-role`,
  `set-work-mem`), `Message::{SessionRoleUpdated, WorkMemUpdated}`,
  `Effect::{SetSessionRole, SetWorkMem}`, `NamePurpose::{SetSessionRole,
  SetWorkMem}`, prompt labels in `src/ui/widgets/overlays.rs`, conditional
  `Effective role` and `work_mem` rows in **Connection details**
  (`src/ui/widgets/palette.rs`), `"Session"` discovery, `src/app/update.rs`,
  and `src/cli/interactive.rs`.
- Focused checks: `role_and_work_mem` unit test (1/1),
  `live_session_timeout_and_readonly` (2/2),
  `session_role_and_work_mem_prompts_emit_effects_reset_and_reject_stale_generations`
  (1/1), `connection_details` UI tests (7/7), `documentation_matches_the_build`
  (26/26), `workflow_contract` (24/24), and live PostgreSQL 18.7
  `interactive_session_role_and_work_mem_controls_work_against_live_postgresql`
  (1/1 in 0.06s) passed.
- Full local suite: `cargo --locked xtask verify` passed (`3,052` tests across
  56 blocks: 0 failed, 0 ignored; plain TCP and verified TLS against disposable
  PostgreSQL 18.7; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset); `cargo --locked xtask security` passed
  7/8 gates (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`,
  `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`,
  `gitleaks`; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18 (plain, TLS, Unix socket), MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Editor buffer switcher, statement navigation, and delete-line (`087`, M41) - 13 December 2026

- Added `BufferManager::{switch_to_id, duplicate_active, close_others}` in
  `src/buffer/mod.rs` (+ sidecar `src/buffer/tests.rs`), `next_statement_start`
  and `prev_statement_start` in `src/query/statements.rs` (+ sidecar
  `src/query/statements/tests.rs`), and `Editor::delete_line` in
  `src/app/editor.rs` (+ sidecar `src/app/editor/tests.rs`).
- Wired `Action::{SwitchEditorBuffer, DuplicateEditorBuffer,
  CloseOtherEditorBuffers, NextStatement, PrevStatement, DeleteLine}`
  (`switch-buffer`, `duplicate-buffer`, `close-other-buffers`, `next-statement`,
  `prev-statement`, `delete-line`), `Purpose::EditorBuffers`,
  `PaletteCommand::SwitchEditorBuffer(u64)`, `"Editor"` discovery entries, and
  offline reducer handlers in `src/app/update.rs` with `[active]`, `[split]`,
  `[pinned]`, and `[unsaved]` status badges plus 1-line SQL previews and
  single-undo LF/CRLF line deletion.
- Focused checks: 12 `buffer::tests`, 19 `query::statements::tests`, 49
  `app::editor::tests`, 32 `app::discovery::tests`,
  `buffer_switcher_duplicate_close_others_statement_nav_and_delete_line_work_offline`,
  26 `documentation_matches_the_build` tests, and 24 `workflow_contract` tests
  passed.
- Full local suite: `cargo --locked xtask verify` passed (`3,049` tests across
  56 blocks: 0 failed, 0 ignored; plain TCP and verified TLS against disposable
  PostgreSQL 18.7; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset); `cargo --locked xtask security` passed
  7/8 gates (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`,
  `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`,
  `gitleaks`; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18 (plain, TLS, Unix socket), MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Result-grid navigation and quick controls (`086`, M40) - 13 December 2026

- Added `MAX_COLUMN_JUMP_ENTRIES = 512`, `MAX_COLUMN_JUMP_PREVIEW_WIDTH = 40`,
  `GridCommand::{JumpToColumn, JumpToRow}`, `parse_row_jump`, and
  `column_jump_preview` in `src/app/grid.rs` (+ sidecar
  `src/app/grid/tests.rs`).
- Wired `Action::{JumpToResultColumn, JumpToResultRow, SortResultColumn,
  ToggleFreezeFirstColumn, ResetResultView}` (`jump-to-column`, `jump-to-row`,
  `sort-result-column`, `toggle-freeze-column`, `reset-result-view`),
  `Purpose::ResultColumnJump`, `PaletteCommand::JumpToResultColumn(usize)`,
  `NamePurpose::JumpToResultRow`, `src/ui/widgets/overlays.rs`,
  `src/ui/widgets/palette.rs`, `"Results"` discovery, and zero-effect
  `OpenResultControls` / reducer transitions in `src/app/update.rs` without
  rerunning SQL or touching editor buffers.
- Focused checks: 24 `app::grid::tests` unit tests (including 2 new parser/preview
  tests), 31 `app::discovery::tests` (including M40 discovery coverage), 4
  `grid_controls` tests, `result_grid_column_and_row_jump_and_direct_controls_work_without_sql`,
  26 `documentation_matches_the_build` tests, and 24 `workflow_contract` tests
  passed.
- Full local suite: `cargo --locked xtask verify` passed (`3,044` tests across
  56 blocks: 0 failed, 0 ignored; plain TCP and verified TLS against disposable
  PostgreSQL 18.7; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset); `cargo --locked xtask security` passed
  7/8 gates (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`,
  `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`,
  `gitleaks`; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18 (plain, TLS, Unix socket), MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Live session TimeZone and application_name controls (`085`, M39) - 13 December 2026

- Added `MAX_TIMEZONE_BYTES = 128`, `MAX_APPLICATION_NAME_BYTES = 63`,
  `parse_timezone_input`, and `validate_application_name_input` in
  `src/connection/target.rs` (+ sidecar `src/connection/target/tests.rs` and
  re-exports in `src/connection/mod.rs`), plus `Session::set_session_timezone`
  and `Session::set_application_name` in `src/postgres/session.rs` serialized
  under `user_sql_gate` using parameterized `pg_catalog.set_config(...)` or
  `RESET` with `SHOW` read-back (`row.get(0)`).
- Wired `Action::{SetSessionTimezone, SetApplicationName}`
  (`set-session-timezone`, `set-application-name`),
  `NamePurpose::{SetSessionTimezone, SetApplicationName}` (allowing empty,
  `default`, or `reset` inputs to reset), prompt labels in
  `src/ui/widgets/overlays.rs`, conditional `Time zone` and `App name` rows in
  `Connection details` (`src/ui/widgets/palette.rs`), `"Session"` discovery,
  `src/app/update.rs`, and `src/cli/interactive.rs`.
- Focused checks: 1 `connection::target` unit test, 2 `live_session_timeout_and_readonly`
  unit/discovery tests, 1 `app::update` reducer test, 7 `connection_details` UI
  tests, 26 `documentation_matches_the_build` tests, and live PostgreSQL 18.7
  `interactive_session_timezone_and_application_name_controls_work_against_live_postgresql`
  passed after final code edits.
- Full local suite: `cargo --locked xtask verify` passed (`3,040` tests across
  56 blocks: 0 failed, 0 ignored; plain TCP and verified TLS against disposable
  PostgreSQL 18.7; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset); `cargo --locked xtask security` passed
  7/8 gates (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`,
  `sidecar unit tests`, `governed prose dashes`, `actionlint`, `zizmor`,
  `gitleaks`; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18 (plain, TLS, Unix socket), MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Result table CSV/JSON copy, column values copy, and VALUES CTE (`084`, M38) - 13 December 2026

- Extended `src/query/copy_sql.rs` (+ sidecar `src/query/copy_sql/tests.rs`)
  with `MAX_TABLE_COPY_ROWS = 200`, `build_table_csv`, `build_table_json`,
  `build_column_values`, and `build_values_cte` (`WITH sample (...) AS (VALUES
  ...) SELECT * FROM sample;`).
- Wired `CopyKind::{TableCsv, TableJson, ColumnValues}` (`src/app/model.rs`,
  strictly value-free `Kind::Copy` review in `src/ui/review.rs`) and
  `Action::{CopyTableAsCsv, CopyTableAsJson, CopyColumnValues, InsertValuesCte}`
  (`copy-table-csv`, `copy-table-json`, `copy-column-values`,
  `insert-values-cte`) across `message.rs`, `ui/keymap.rs`, `"Results"`
  discovery, and `src/app/update.rs` with shared `project_visible_table` and
  column/job/byte staleness checks.
- Focused checks: 12 `query::copy_sql` unit tests, 3 `values_cte`
  unit/discovery/reducer tests,
  `ui::review::tests::copy_csv_and_markdown_reviews_stay_value_free_and_render_at_40x8`,
  `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal`, and 26
  `documentation_matches_the_build` tests passed after final code edits.
- Full local suite: `cargo --locked xtask verify` passed for offline/workspace
  gates (`3,037` tests across 56 blocks: 0 failed, 0 ignored; formatting,
  clippy, rustdoc, workspace, and documentation tests passed; `database-backed
  tests` and `Unix socket integration` skipped locally with no running dev
  database); `cargo --locked xtask security` passed 7/8 gates (`policy &
  supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`,
  `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`; `cargo-deny`
  skipped locally as not on `PATH`). Hosted CI covers PostgreSQL 14-18 (plain,
  TLS, Unix socket), MSRV 1.90, Clippy, Windows/macOS/Linux, `cargo-deny`, and
  CodeQL.

## Object Tree quick UPDATE, DELETE, and qualified name copy (`083`, M37) - 13 December 2026

- Extended `src/query/object_sql.rs` (+ sidecar `src/query/object_sql/tests.rs`)
  with `ObjectSqlError::NoUpdatableColumns`, `build_qualified_name_sql`,
  `build_update_template_sql` (excluding primary-key and server-defaulted
  columns from `SET`, guarding with primary-key `WHERE` predicates or
  `WHERE /* add condition */ false;`, deduplicating placeholders across `SET`
  and `WHERE`, and enforcing `MAX_DISTINCT_PARAMETERS = 64`), and
  `build_delete_template_sql`.
- Wired `CopyKind::ObjectQualifiedName` (`src/app/model.rs`, value-free
  `Kind::Copy` review in `src/ui/review.rs`) and
  `Action::{ObjectUpdateTemplate, ObjectDeleteTemplate, ObjectInsertQualifiedName, ObjectCopyQualifiedName}`
  (`object-update-template`, `object-delete-template`, `object-insert-name`,
  `object-copy-name`) across `message.rs`, `ui/keymap.rs`, `"Objects"` discovery,
  and `src/app/update.rs` (including selection/generation/size staleness
  checks for opt-in OSC 52 copy).
- Focused checks: 16 `query::object_sql` unit tests, 4 `object_quick`
  discovery/reducer tests, `wide_insert_template_keeps_the_draft_on_palette_and_direct_refusal`,
  `ui::review::tests::copy_csv_and_markdown_reviews_stay_value_free_and_render_at_40x8`,
  and 26 `documentation_matches_the_build` tests passed after final code edits.
- Full local suite: `cargo --locked xtask verify` passed for offline/workspace
  gates (`3,033` tests across 56 blocks: 0 failed, 0 ignored; formatting,
  clippy, rustdoc, workspace, and documentation tests passed; `database-backed
  tests` and `Unix socket integration` skipped locally with no running dev
  database); `cargo --locked xtask security` passed 7/8 gates (`policy &
  supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`,
  `governed prose dashes`, `actionlint`, `zizmor`, `gitleaks`; `cargo-deny`
  skipped locally as not on `PATH`). Hosted CI covers PostgreSQL 14-18 (plain,
  TLS, Unix socket), MSRV 1.90, Clippy, Windows/macOS/Linux, `cargo-deny`, and
  CodeQL.

## Live transaction isolation controls and enriched session details (`082`, M36) - 8 December 2026

- Extended `src/query/tx.rs` (+ sidecar `src/query/tx/tests.rs`) with
  `IsolationLevel::{ReadCommitted, RepeatableRead, Serializable}`,
  `TxOperation::BeginWithIsolation`, and `format_set_session_isolation_sql`, and
  extended `src/postgres/session.rs` (`TxControlOutcome::isolation` via `SHOW
  transaction_isolation` on `Begin`/`BeginWithIsolation` plus
  `Session::set_session_isolation` with `SHOW default_transaction_isolation`
  read-back under `user_sql_gate`).
- Wired `Action::SetSessionIsolation` (`set-session-isolation`) and
  `Action::BeginTransactionWithIsolation` (`begin-transaction-isolation`) across
  `message.rs`, `model.rs`, `palette.rs` (`Purpose::SetSessionIsolation` and
  `Purpose::BeginWithIsolation`), `ui/keymap.rs`, `discovery.rs`, `update.rs`,
  and `cli/interactive.rs` without touching the editor draft or history.
- Surfaced `[iso: RR]` / `[iso: SER]` header badges for elevated active/failed
  transactions in `src/ui/widgets/header.rs` and added compact `Backend`,
  conditional `Transaction`, and conditional `Isolation` rows to read-only
  `Connection details` (`src/ui/widgets/palette.rs`), preserving `140x34` fit.
- Focused checks: 4 `query::tx` unit tests, 4 `isolation` tests (unit,
  discovery, reducer, UI layout), 7 `connection_details` UI tests, 26
  `documentation_matches_the_build` tests, and 1 live PostgreSQL 18.7
  `interactive_transaction_isolation_controls_work_against_live_postgresql` test
  passed after final code edits.
- Full local suite: `cargo --locked xtask verify` passed (`3,028` tests across
  56 blocks: 0 failed, 0 ignored; 108/108 `postgres_integration` live against
  disposable PostgreSQL 18.7 plain TCP and verified TLS; `Unix socket
  integration` skipped locally with `IGNATIUS_TEST_PG_SOCKET_URI` unset);
  `cargo --locked xtask security` passed 7/8 gates (`policy & supply-chain
  contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit tests`, `governed prose
  dashes`, `actionlint`, `zizmor`, `gitleaks`; `cargo-deny` skipped locally as
  not on `PATH`).

## Statement-level editor transforms (`081`, M35) - 8 December 2026

- Added pure offline transform module `src/query/statement_ops.rs` and sidecar
  tests in `src/query/statement_ops/tests.rs` (`MAX_STATEMENT_OP_BYTES = 1 MiB`),
  implementing `format_statement_at`, `toggle_statement_comment_at`,
  `wrap_statement_in_cte_at` (`SELECT`/`VALUES` into `WITH base AS (...) SELECT * FROM base`,
  preserving leading `--` comments and refusing writes/existing CTEs), and
  `extract_statement_for_copy`.
- Wired `Action::FormatStatement` (`format-statement`),
  `Action::ToggleStatementComment` (`toggle-statement-comment`),
  `Action::WrapStatementInCte` (`wrap-statement-in-cte`), and
  `Action::CopyStatementSql` (`copy-statement-sql`, `CopyKind::StatementSql`
  via value-free opt-in OSC 52 confirmation in `src/ui/review.rs` with editor
  revision staleness verification) across `Action`, `ui::keymap::CONFIGURABLE`,
  `"Editor"` offline discovery, and `src/app/update.rs`.
- Focused checks: 4 `query::statement_ops` unit tests, 2 `app::update` reducer
  tests, 1 `app::discovery` test, 1 `ui::review` test, and 26
  `documentation_matches_the_build` contract tests passed.
- Full local suite: `cargo --locked xtask verify` + `cargo --locked xtask security`
  passed after final code edits (3,170 tests across 60 blocks passed, 0 failed,
  0 ignored against disposable PG 18.7 over plain TCP and verified TLS;
  `Unix socket integration` skipped locally with `IGNATIUS_TEST_PG_SOCKET_URI`
  unset; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18, Unix socket, MSRV 1.90, Clippy, Windows/macOS/Linux,
  `cargo-deny`, and CodeQL.

## Live session timeout and read-only controls (`080`, M34) - 8 December 2026

- Added `SessionTimeoutKind`, `format_timeout_input`, and
  `format_set_read_only_sql` in `src/connection/target.rs` (re-exported from
  `src/connection/mod.rs`) plus `Session::set_session_timeout` and
  `Session::set_session_read_only` in `src/postgres/session.rs` serialized under
  `user_sql_gate` with `SHOW` and `pg_is_in_recovery()` read-back.
- Wired `Action::SetStatementTimeout` (`set-statement-timeout`),
  `Action::SetLockTimeout` (`set-lock-timeout`), `Action::SetIdleInTxTimeout`
  (`set-idle-in-tx-timeout`), and `Action::ToggleReadOnly` (`toggle-read-only`)
  across `Action`/`Effect`/`Message`, `NamePurpose::SetSessionTimeout`,
  `pending_read_only_disable` `[PROD]` confirmation review (`src/ui/review.rs`),
  `CONFIGURABLE` (`docs/design/keymap.md`), `"Session"` discovery
  (autocommit-gated `toggle-read-only`), and `src/cli/interactive.rs`.
- Focused checks: 1 `connection::target` unit test, 2 `app::update` reducer
  tests, 1 `app::discovery` test, 1 live PostgreSQL 18.7 integration test
  (`interactive_session_timeout_and_readonly_controls_work_against_live_postgresql`),
  and 26 `documentation_matches_the_build` contract tests passed.
- Full local suite: `cargo --locked xtask verify` + `cargo --locked xtask security`
  passed after final code edits (3,163 tests across 60 blocks passed, 0 failed,
  0 ignored against disposable PG 18.7 over plain TCP and verified TLS;
  `Unix socket integration` skipped locally with `IGNATIUS_TEST_PG_SOCKET_URI`
  unset; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18, Unix socket, MSRV 1.90, Clippy, Windows/macOS/Linux,
  `cargo-deny`, and CodeQL.

## Result copy Markdown/CSV and row insert SQL (`079`, M33) - 8 December 2026

- Extended `src/query/copy_sql.rs` and `src/query/copy_sql/tests.rs` with
  `MAX_MARKDOWN_COPY_ROWS = 200`, `build_row_insert`, `build_row_csv` (RFC 4180
  two-line CSV distinguishing SQL `NULL` from `""`), and `build_markdown_table`
  (GFM pipe escaping, newline normalization, `NULL_MARKER`, 200-row cap, and
  1 MiB payload / NUL-byte bounds).
- Wired `Action::InsertRowSql` (`insert-row-sql`, inferring safe single-table
  targets via `parse_update_source` or `"table_name"` placeholder with
  single-undo editor paste), `Action::CopyRowAsCsv` (`copy-row-csv`),
  `Action::CopyRowAsMarkdown` (`copy-row-markdown`), and
  `Action::CopyTableAsMarkdown` (`copy-table-markdown`, respecting visible rows
  and columns) across `Action`, `CopyKind`, `ui::review` (value-free OSC 52
  prompts), `ui::keymap::CONFIGURABLE`, `discovery`, and `app::update`.
- Focused checks: 3 new pure `copy_sql` tests (10 total in `copy_sql`), 2 `app::update`
  reducer tests (`insert_row_sql`, `copy_row_csv_and_markdown_and_table_markdown`),
  1 `app::discovery` test, 1 `ui::review` test, and 26 `documentation_matches_the_build`
  contract tests passed.
- Full local suite: `cargo --locked xtask verify` + `cargo --locked xtask security`
  passed after final code edits (3,158 tests across 60 blocks passed, 0 failed,
  0 ignored against disposable PG 18.7 over plain TCP and verified TLS;
  `Unix socket integration` skipped locally with `IGNATIUS_TEST_PG_SOCKET_URI`
  unset; `cargo-deny` skipped locally as not on `PATH`). Hosted CI covers
  PostgreSQL 14-18, Unix socket, MSRV 1.90, Clippy, Windows/macOS/Linux,
  `cargo-deny`, and CodeQL.

## SQL statement outline and quick jump (`078`, M32) - 8 December 2026

- Added pure offline outline extractor `src/query/outline.rs` and sidecar unit
  tests in `src/query/outline/tests.rs` (`MAX_OUTLINE_BYTES = 1_048_576`,
  `MAX_OUTLINE_STATEMENTS = 500`, `MAX_OUTLINE_PREVIEW_LINES = 24`,
  `MAX_OUTLINE_PREVIEW_BYTES = 2048`), reusing `query::statements::split` and
  `query::classify::classify` to extract numbered statements, `-- @name:`
  comment labels, 1-based line ranges, advisory keyword impact tags, and
  caret-nearest pre-selection (`active_item_index`) with zero database or disk
  side effects.
- Wired `Action::StatementOutline` (`statement-outline` in
  `ui::keymap::CONFIGURABLE` and `docs/design/keymap.md`),
  `Purpose::StatementOutline`, `PaletteCommand::JumpToOffset(usize)`,
  `Palette::from_statement_outline` with Spotlight SQL preview at `120x32` and
  clean `40x8` / ASCII / `NO_COLOR` list degradation, `"Editor"` offline
  discovery availability, and zero-mutation caret jumps in `src/app/update.rs`.
- Focused checks: 11 M32 tests (6 `query::outline`, 2 `app::update`,
  1 `app::discovery`, 1 `app::palette`, 1 `ui::widgets::palette`) and 26
  `documentation_matches_the_build` contract tests passed.
- Full local suite: `cargo --locked xtask verify` (3,151 tests across 60 blocks
  passed, 0 failed, 0 ignored against disposable PG 18.7 over plain TCP and
  verified TLS; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset) and `cargo --locked xtask security`
  (7/7 executed gates passed; `cargo-deny` skipped locally as not on `PATH`).
  Hosted CI covers PostgreSQL 14-18, Unix socket, MSRV 1.90, Clippy,
  Windows/macOS/Linux, `cargo-deny`, and CodeQL.

## Interactive transaction controls and savepoints (`077`, M31) - 8 December 2026

- Added `src/query/tx.rs` (`MAX_SAVEPOINTS = 64`, `MAX_SAVEPOINT_NAME_BYTES = 63`,
  `validate_savepoint_name`, `build_tx_sql` with `quote_identifier`) and
  `Session::execute_transaction_control` in `src/postgres/session.rs` serialized
  under `user_sql_gate` with `ReadyForQuery` read-back so `SET TRANSACTION
  ISOLATION LEVEL` remains valid after `BEGIN`.
- Wired `begin-transaction`, `commit-transaction` (with explicit `Kind::Production`
  confirmation on `PROD` targets), `rollback-transaction`, `create-savepoint`,
  `rollback-to-savepoint` (available in both `Open` and `Failed` transactions),
  and `release-savepoint` across `Action`/`Effect`/`Message`, `NamePrompt`,
  `Model::savepoints`, `CONFIGURABLE` (`docs/design/keymap.md`), wide-header
  `[sp: N]` display yielding before safety capsules at `40x8`, and `src/cli/interactive.rs`.
- Focused checks: 3 `query::tx` tests, 2 `app::update` reducer tests (preconditions,
  stack lifecycle, generation guard, editor preservation, `PROD` commit review),
  1 `app::discovery` test, 2 `40x8` header/overlay UI tests, and 1 live
  PostgreSQL 18.7 integration test (`interactive_transaction_controls_and_savepoint_recovery_work_against_live_postgresql`)
  all passed.
- Full local suite: `cargo --locked xtask verify` and `cargo --locked xtask security`
  passed after final edits (2,993 tests across 56 blocks against disposable PG 18.7
  over plain TCP and verified TLS; `Unix socket integration` skipped locally with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset; `cargo-deny` skipped locally as not on `PATH`).
  Hosted CI validates `PostgreSQL 18 Unix socket`, `PostgreSQL 14-18`, MSRV 1.90,
  `Dependency advisories and licences`, Windows/macOS/Linux, and CodeQL.

## Resolve RUSTSEC-2026-0650, refresh PG 15-18 digests, and sync M29-M30 roadmap - 8 December 2026

- Scheduled `main` CI run `47831250429` failed on `RUSTSEC-2026-0650`
  (`serde_json` `1.0.154` < `1.0.157`, `$serde_json::private::RawValue` stack
  overflow) and `Reviewed PostgreSQL fixture drift` (`postgres:15-alpine` digest
  moved). Open Dependabot PRs `#261` (`github/codeql-action` v4.39.5) and
  `#262` (`clap` 4.6.10, `toml` 1.2.3) were verified green and merged into `main`
  (`cf201bb`).
- Updated `serde_json` to `1.0.157` in `Cargo.lock` and refreshed
  `docker/postgres-images.env` to the 2026-12-08 multi-platform digests for
  PostgreSQL 14.25 (Alpine 3.24) and 15.20, 16.16, 17.12, and 18.7 (Alpine 3.25).
  Reconciled `docs/product/roadmap.md` and `docs/product/agent-delivery-plan.md`
  to include M29 (`075-first-run-studio-tuner-and-font-setup`, PR `#213`) and
  M30 (`076-guided-command-editing-and-workbench-qa`, `T001-T061`, PR `#287`).
- Focused checks: all five `postgres:{14,15,16,17,18}-alpine` registry digests
  matched `docker/postgres-image.sh`; `documentation_matches_the_build` (26/26)
  and `workflow_contract` (24/24) passed.
- Full local suite: `cargo --locked xtask verify` passed 2,984 tests across 56
  test blocks against refreshed disposable PostgreSQL 18.7 over plain TCP and
  verified TLS (`formatting`, `lints`, `API documentation`, `workspace tests`,
  `documentation tests`, `database-backed tests`). `Unix socket integration`
  skipped locally because `IGNATIUS_TEST_PG_SOCKET_URI` was unset.
- Security gates: `cargo --locked xtask security` passed 7/8 gates
  (`policy & supply-chain contracts`, `AGENTS.md == CLAUDE.md`, `sidecar unit
  tests`, `governed prose dashes`, `actionlint`, `zizmor`, and `gitleaks` over
  605 commits); `cargo-deny` skipped locally because `cargo-deny` is not on
  `PATH`. Hosted CI covers `Dependency advisories and licences` and `PostgreSQL
  18 Unix socket`.

## Find and confirm guided psql edits (`076` T061) - 5 December 2026

- On `03051e0`, an owned 40x8 macOS 27.2.1 arm64 PTY showed 30 matches for
  `watch`, zero for `repeat query` in Prepare, and no action on one click
  of the completed Remove review. A separate rejected-paste probe staged a
  bare `\watch` with a two-second default when Enter followed the message.
- The command palette now offers Prepare from recognized searches and
  carries the filter into the picker. The same 40x8 terminal displayed
  three relevant `watch` matches and previewed standalone `\watch` for
  `repeat query`. It staged `\dv` from `list views`, removed it with one
  click after review and restored it with Undo. Repeating the old
  double-click gesture kept focus in the editor and preserved immediate Undo.
- A refused multiline watch paste kept the argument prompt open with
  Cancel available. Correcting the value staged `\watch 17` as a draft
  edit. Reducer checks exercise both keyboard confirmation paths, the old
  Apply position, the ready/current Remove guards and exact draft history.
  Both observed PTYs restored the alternate screen on Ctrl+Q.
- All 51 guided-command terminal contracts passed. The locked verifier
  passed 2,984 tests across 56 suites with PostgreSQL 18.7 over plain TCP,
  verified TLS and a private native Unix socket. All eight locked security
  gates passed, and AGENTS.md matched CLAUDE.md byte for byte.

## Keep editor status visible at 40x8 (`076` T060) - 5 December 2026

- The previous build clipped the dirty badge at 40x8. The new editor title
  keeps a readable caret position and uses `unsaved` when the full modified
  badge would not fit. Narrow panes abbreviate long coordinates. The draft
  keeps its text rows and the recovery warning keeps priority.
- An owned macOS 27.2.1 arm64 PTY painted `line 1, column 24 unsaved` above
  the full draft and restored the terminal on Ctrl+Q. Rendering checks cover
  all four colour depths, all three glyph tiers and the width transitions.
- The old guided INSERT test accepted a pre-resize transcript replayed at
  40x8. The revised check waits for the compact Objects header, expanded
  relation and retained-result footer. An owned PostgreSQL 18.7 socket PTY
  confirmed the limit notice after a single F2 press. All 49 guided-command
  contracts passed in the isolated candidate run.
- The full locked verifier passed 2,976 tests across 56 suites with
  PostgreSQL 18.7 over plain TCP, verified TLS and a native Unix socket.
  All eight locked security gates passed.

## Protect the crash recovery slot (`043` T018) - 5 December 2026

- Two owned macOS PTYs reproduced a lost checkpoint in `0236e0f`. A draft
  in the second workbench replaced the first workbench's draft. A separate
  clean Quit replaced the other workbench's dirty checkpoint with a clean
  marker, so headless restore returned no draft.
- The first enabled workbench now claims the existing recovery slot for its
  lifetime. Another workbench can edit SQL and sees a warning to save its
  drafts. Headless status and restore can read the checkpoint. Headless
  discard requires an idle slot. A failed interactive discard keeps the
  decision open for retry or restore.
- The 70 focused library checks and all 14 recovery contracts passed.
  Owned macOS 27.2.1 arm64 PTYs confirmed early and late contention, exact
  checkpoint preservation, lock release after interruption, and discard
  retry. A separate 40x8 inspection showed the warning and edited SQL together.
  The `--no-history` control created no recovery directory.
- The full locked verifier passed 2,973 tests across 56 suites with
  PostgreSQL 18.7 over plain TCP, verified TLS and a native Unix socket.
  All eight locked security gates passed. One guided INSERT PTY frame wait
  failed on the first full run. The test passed five isolated retries, its
  full contract suite and the full verifier rerun.

## Verify real resource and file-recovery paths (W10-014) - 5 December 2026

- The standalone resource suite now uses the real configuration Save and Load
  paths. It checks an atomic replacement, Unix owner-only file permissions,
  the preserved bytes at an occupied destination and a nearby saved file,
  and cleanup of a temporary sibling after publication fails.
- An isolated fault injection omitted that cleanup. The revised test failed
  on the leftover file. After the source was restored, all four standalone
  W10 checks passed.
- The six live result retention and streaming cases passed over plain TCP
  and again over verified TLS on PostgreSQL 18.7. Each run recorded all 12
  fixture health checks with the three seeded rows intact.
- The full locked verifier passed 2,962 tests in 56 suites, including the
  native PostgreSQL Unix socket gate. All eight locked security gates
  passed. The delivery PR records hosted acceptance.

## Keep the missing-tail warning after recovery (`043` T017) - 5 December 2026

- An owned PTY restored a truncated draft and checkpointed its exact
  1 MiB prefix. After a second crash, the old client reported zero
  truncated buffers and omitted the SQL warning. The new PTY test failed
  on that runtime.
- The editor now carries the existing version 1 missing-tail marker through
  edits, saves and checkpoints. Loading a complete source clears it even
  with identical bytes. Undo and Redo restore the marker with the text.
- The 86 focused checks passed. An owned macOS 27.2.1 arm64 PTY exercised
  acceptance, a second crash and headless restore. It verified the exact
  prefix and warning, with one truncated draft still reported. The existing
  SIGTERM and both guided-watch PTYs passed alongside it.
- The full locked verifier passed 2,962 tests across 56 suites, with
  PostgreSQL 18.7 over plain TCP, verified TLS and a native Unix socket.
  All eight locked security gates passed. The delivery PR records hosted
  checks.

## Guide watch edits for existing directives (`076` T059) - 5 December 2026

- An owned PTY reproduced two guided-watch defects. Prepare offered Append
  when a comment followed an existing live watch. Remove reviewed only the
  final token on a repeated-watch line and left a bare watch in the draft.
  Both new PTY tests failed on the old parser.
- Prepare now offers the standalone watch in a new scratch tab when a live
  directive is already present. With repeated live tokens on a target line,
  Edit arguments and Remove show `Repeated \watch. Edit the line.` in the
  search and for direct actions. Quoted lookalikes and valid separate-line
  targets follow their ordinary paths.
- The 40 focused tests passed, including owned macOS 27.2.1 arm64 PTYs.
  They verified the staged standalone bytes, exact original draft and caret,
  compact guidance, keyboard and pointer refusal, and terminal restoration.
  At 40x8 both searches retain their filter and Close action.
- Both W10 latency checks passed. Debug p95 was 5.11 ms for input, palette
  and completion and 5.03 ms for grid interaction at 1,000 retained rows,
  with 100 measured actions per scenario.
- The full locked verifier passed 2,957 tests across 56 suites, with
  PostgreSQL 18.7 over plain TCP, verified TLS and a native Unix socket.
  All eight locked security gates passed. Hosted checks are recorded on
  the delivery PR.

## Preserve drafts on Unix SIGTERM (`043` T016) - 5 December 2026

- An owned PTY confirmed a dirty unclean draft before SIGTERM. The old client
  restored the terminal and exited zero but marked the journal clean, so
  headless restore refused the exact draft. The new PTY regression also
  failed on that runtime.
- External termination now forces the current recovery checkpoint and keeps
  it eligible for restore. Deliberate Quit keeps the clean-exit policy. An
  undecided or damaged journal is protected by the existing checkpoint
  guards, and recovery opt-out still applies.
- The 48 focused checks passed. On macOS 27.2.1 arm64, owned PTYs verified
  exact headless and in-editor restore, an unchanged pending journal after
  another SIGTERM, a clean Ctrl+Q after restore, and cooked input and terminal
  mode restoration. An independent replay recovered the same exact draft.
- The full locked verifier passed 2,950 tests across 56 suites, with
  PostgreSQL 18.7 over plain TCP, verified TLS and a native Unix socket. All
  eight locked security gates passed. Linux and macOS CI now require the
  Unix PTY launcher before the suite. The delivery PR records hosted evidence.

## Explain the wide INSERT limit before staging (`076` T058) - 5 December 2026

- An owned PTY staged a 65-value INSERT and only explained the 64-name limit
  on Run. The builder now checks the existing limit against writable columns
  before staging. The command palette shows the count, limit and Column list
  route, and keeps the filter and draft in place on keyboard or mouse input.
- At 40x8, a configured direct binding shows the count in the Objects title
  beside an independent footer warning for retained results. When a query
  error owns the compact body, the limit uses the footer. Continued navigation
  clears the transient notice.
- All 16 focused checks passed. Owned macOS 27.2.1 arm64 PTYs on PostgreSQL
  18.7 verified the one-row retention warning, both refusal routes, and exact
  preservation of the source and caret. The wider replay reached the first
  prompt at 64 and inserted all 65 names through Column list with one Undo.
- All four W10 contracts passed. Across 100 measured actions per scenario,
  the debug-build p95 was 5.78 ms for input, palette and completion and
  5.51 ms for interaction with a 1,000-row result grid.
- The full locked verifier passed 2,949 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.

## Generate INSERT templates with server defaults (`076` T057) - 5 December 2026

- The workbench previously prompted for an always-generated identity and a
  generated expression column. PostgreSQL 18.7 rejected the bound INSERT
  with SQLSTATE `428C9`. Generated templates now leave those values to
  PostgreSQL and prompt for columns that accept explicit values.
- A known nonempty set made entirely of server-generated columns uses
  `DEFAULT VALUES`. Missing or failed metadata asks for loaded columns.
  SELECT previews and column lists still include every loaded column.
- All 13 focused checks passed. Owned macOS 27.2.1 arm64 PTYs with PostgreSQL
  18.7 observed one writable prompt and a generated identity and stored
  expression in the inserted row. An identity-only table inserted one row
  with no prompt. The maintained socket check also verified one Undo,
  source-file preservation and terminal restoration.
- The real metadata and binding test passed with PostgreSQL 18.7 over a
  Unix socket and verify-full TLS. The full locked verifier passed 2,941
  tests with plain TCP, verified TLS and a native Unix socket. The delivery
  PR records the hosted PostgreSQL 14 through 18 matrix and CodeQL evidence.

## Preserve exact catalogue SQL in the editor (`076` T056) - 5 December 2026

- Quick SELECT previously converted a literal CR in a relation name and
  CRLF in a column name to LF. The captured SQL referred to a different
  relation and PostgreSQL rejected it. All four quick SQL generators and
  the Objects, Dependencies and filtered History palette entries now splice
  their SQL bytes at the caret as one edit.
- All 39 focused checks passed. They cover mixed line endings, doubled
  identifier quotes, active-tab and caret identity, ordinary paste and the
  palette's raw 1 MiB boundary. One Undo restores the draft and caret.
- An owned macOS 27.2.1 arm64 PTY with PostgreSQL 18.7 captured the exact
  generated SQL from a selected column. The editor stayed local until
  Ctrl+R returned the seeded row. Undo restored the exact draft, and
  exit restored terminal modes and preserved the fixture file. The same
  contract runs in the hosted Linux socket job.
- The full locked verifier passed 2,935 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.

## Run the watch selected in the editor (`076` T055) - 5 December 2026

- An owned PTY ran `SELECT 731`, then placed the caret on `\watch` below
  `SELECT 8642`. Ctrl+T polled 731. Run Statement on the directive now
  polls the SQL statement immediately before it. Run Buffer polls the
  whole SQL prefix.
- A caret on ordinary SQL runs that statement once. The full directive
  must validate before it can send SQL or change a timer. Genuine
  standalone watch still uses the last eligible query. The first watch
  execution keeps the original statement number and source position.
- All 40 focused watch checks and 10 watch-related PTY tests passed. The
  regression on an owned macOS 27.2.1 arm64 PTY used PostgreSQL 18.7 and
  observed the selected SQL at iteration two. The earlier statement in
  the draft would have failed if executed.
- The full locked verifier passed 2,932 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence. Installed terminal and screen-reader
  acceptance remains open under W08.

## Keep a watch separate from one-time production review (`076` T054) - 5 December 2026

- A watch previously opened the ordinary production review when its SQL
  needed confirmation. Accepting it ran the query once without starting a
  timer. The workbench now explains the read requirement before a prompt
  or execution.
- Both watch forms share the ordinary advisory impact check, including the
  strongest statement in a batch. The refusal preserves any active timer.
  Ordinary Run retains the one-time review. A read-classified PROD watch
  starts on its first execution and resumes on the timer.
- 29 focused watch checks passed, including companion and standalone
  refusal, typed review after ordinary Run, preservation of an existing
  read watch, and the non-production manual watch control.
- Owned macOS 27.2.1 arm64 PTYs against a PROD-labelled private PostgreSQL
  18.7 socket verified the refusal, guided removal followed by a reviewed
  run, and an eligible read watch through its second iteration.
- The full locked verifier passed 2,920 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.

## Treat CRLF as one editing boundary (`076` T053) - 5 December 2026

- An owned PTY captured four editing errors in a mixed LF and CRLF script.
  End could place the caret between the separator bytes. Typing, Backspace,
  Delete and commenting an indented blank line could split the pair.
- The caret, renderer and pointer use the visible line body. Deleting across
  a CRLF removes the whole pair. Enter and Duplicate line reuse the local
  line ending. Activating a catalogue name inserts exact quoted bytes in
  one edit, and a line move explains a conflict between a literal CR and LF.
- 164 focused editor checks passed. Three owned macOS 27.2.1 arm64 PTY
  contracts captured exact edit and Undo bytes, verified a compact edit
  across a resize, and saw the complete move notice at 40x8. The original
  files and terminal modes were preserved.
- All four W10 resource contracts passed. Across 100 measured actions per
  scenario, the debug-build p95 was 5.08 ms for input, palette and
  completion and 5.14 ms for interaction with a 1,000-row result grid.
- The full locked verifier passed 2,917 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.

## Keep named parameters out of watch scheduling (`076` T052) - 5 December 2026

- Prepare offered to append `\watch` to a named-parameter query. Run prompted
  for a value and returned once. For that draft, Prepare now offers the
  standalone watch start command. The label shows "Last query" at 40x8.
- Both companion watch and standalone watch of a parameterized result
  explain the SQL requirement before opening a prompt or sending a query.
  A refusal preserves the active watch. Ordinary Run still prompts for
  one execution. Colons in casts, strings, quoted identifiers and comments
  remain eligible for watch.
- All 26 focused watch tests passed. Owned macOS 27.2.1 arm64 PTYs covered
  wide and compact Prepare, live refusal on PostgreSQL 18.7, guided removal,
  one ordinary prompted result, preserved source and terminal restoration.
- The full locked verifier passed 2,905 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The hosted Linux socket
  job also runs the live regression. The delivery PR records hosted
  acceptance.
- On the first hosted attempt, the Linux socket test waited for a refusal
  after sending Run without a connection-specific readiness check. It now
  waits for the connected Run hint. The separate crash-recovery PTY timed
  out on a partial startup frame. The reader and writer now use independent
  capture handles so a reader rewind cannot move the writer's offset.
  [Socket job](https://github.com/tkomane/ignatius/actions/runs/47524187214/job/145686883072)
  [Linux job](https://github.com/tkomane/ignatius/actions/runs/47524187214/job/145686883079)

## Preserve line separators when moving SQL (`076` T051) - 5 December 2026

- Both Move line directions previously changed `SELECT 1;\r\nSELECT 2;`
  into `SELECT 2;\nSELECT 1;\r`. The line swap moved a CR with the SQL.
- Move line up and down now swap the line text while retaining each LF or
  CRLF separator at the same line position. The caret follows the moved text
  and the edit remains one Undo step.
- Focused tests covered mixed line endings, a UTF-8 caret, the empty final
  line, boundary no-ops and Undo/Redo. Owned macOS 27.2.1 arm64 PTYs captured
  the exact SQL after moving up and down, then captured the original bytes
  after one Undo. Both source files and terminal modes were preserved.
- The full locked verifier passed 2,901 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.

## Insert snippets at the editor caret (`076` T050) - 5 December 2026

- Inserting a snippet replaced a whitespace-only draft and left it clean.
  Inserting into a nonempty draft added two newlines. At 16 tabs, the new-tab
  action closed the snippet library without opening the selection.
- Insert now splices the loaded SQL body at the caret and marks the current
  tab modified. Empty insertion and the full-tab limit keep the selected
  snippet visible with an explanation. Navigating clears the previous notice.
- Focused checks covered exact whitespace, CRLF, a body over 1 MiB, tab and
  file identity, and Undo and Redo. Owned macOS 27.2.1 arm64 PTYs verified
  exact saved bytes before and after one Undo, both refusal notices at 40x8,
  the original files and terminal restoration.
- Five owned 120x32 debug PTY trials inserted and undid a 1,120,058-byte
  snippet. The time from Enter to the painted editor was 313 ms median and
  427 ms maximum. Both fixture files kept their original bytes.
- The full locked verifier passed 2,897 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery PR records
  hosted CI and CodeQL evidence.
- The first hosted Linux run passed both new snippet journeys. An existing
  keyboard-only guided-command fixture timed out on Ctrl+Q after its final
  resize. The fixture now waits for the painted wide sidebar and compact
  editor geometry before sending the next key. Eight consecutive macOS PTY
  replays restored terminal modes. The final frame from the Linux failure
  is unavailable, so the cause remains open.
  [First Linux job](https://github.com/tkomane/ignatius/actions/runs/47516756640/job/145663907184)

## Edit Save names and psql arguments at the caret (`076` T049) - 5 December 2026

- At 40x8 on `1c51271`, Left followed by typing replaced the selected psql
  argument and appended to the Save name. Left, Right, Home and End now
  move the caret. Clicking the value places it at a painted boundary.
  Typing still replaces an initial argument selection in one step.
- The field keeps complete graphemes together when editing and clipping.
  Redaction runs over the entire value before painting. A masked span has
  one pointer target. The first click that detects a resize waits for the
  new frame. Apply, Stage and Save keep their existing confirmation checks.
- Focused checks covered Unicode edits, redaction, compact layout and
  resize. Two owned macOS 27.2.1 arm64 PTYs verified the exact saved bytes,
  one-step argument Undo and terminal restoration. The portable Windows
  journey driver replayed selection, movement, deletion and insertion
  through a macOS PTY. Hosted ConPTY evidence belongs to the delivery PR.
- In a 40x8 debug PTY, 1 MiB of synthetic paste took 39 seconds during PTY
  writes and another 45 ms to a complete frame. Home and End measured
  40.3 ms p95 over 24 frames with that field populated. Paste timing in
  installed terminals remains open.
- The full locked verifier passed 2,892 tests, including PostgreSQL 18.7
  plain TCP, verified TLS and the native Unix socket. The delivery PR
  records hosted CI and CodeQL evidence.

## Wait for painted file removal reviews (`076` T048) - 5 December 2026

- The first Linux run on `5183cea` passed the new Save correction journey.
  The redacted-removal fixture sent Enter and immediately resized without
  observing the wide review. Its last frame was still the compact picker.
  [First Linux job](https://github.com/tkomane/ignatius/actions/runs/47508394458/job/145637819035)
- The failed-job rerun passed on the same merge commit, including the
  redacted-removal fixture.
  [Linux rerun](https://github.com/tkomane/ignatius/actions/runs/47508394458/attempts/2)
- The fixture observes each completed wide review before resizing. It
  attempts Enter and then Keep while the compact snippet review owns
  input, verifies the exact bytes and recovery paths, and waits for the
  wide library before opening the snippet in a tab.
- Ten consecutive replays in owned macOS 27.2.1 arm64 PTYs preserved the
  original files, showed the redacted tab title and confirmed Ctrl+Q and
  terminal restoration.
- The locked verifier passed 2,883 tests with PostgreSQL 18.7 over plain
  TCP, verified TLS and a native Unix socket.

## Keep an invalid Save name editable (`076` T047) - 5 December 2026

- On `b09798b`, saving `ops/audit/` at 40x8 closed the field and showed a
  clipped error. Reopening Save offered an empty field. Typing a valid name
  again wrote the correct bytes while the previous error stayed visible.
- Save now uses the library's filename rules before requesting a write.
  The prompt retains the name and shows the first correction, including
  `Remove the final /` for this case. An input edit clears the hint.
  The same parser supplies the existing CLI diagnostics and filename
  normalization. The reviewed editor source still controls acceptance.
- Focused tests verified validation order, filename spelling, stale-source
  dismissal and the request boundary. An owned macOS 27.2.1 arm64 PTY
  reached the same prompt by keyboard and mouse, removed the slash with one
  Backspace, checked the exact saved and original file bytes, and observed
  Ctrl+Q and terminal restoration.
- The full locked verifier passed 2,883 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and a native Unix socket. The delivery pull
  request carries the hosted CI and CodeQL evidence.

## Complete psql commands and review file removals (`076` T045-T046) - 5 December 2026

- On `afe26aa`, editor completion could insert `ADD` after a lone backslash.
  Explicit completion now offers supported standalone psql command names
  offline. Enter or double-click replaces the name in the current tab,
  preserving the argument and terminator. One Undo restores the original
  text and caret. Run remains separate.
- A synthetic saved query and snippet previously offered Move after
  redaction hid part of the filename. Both reviews now show the reason and
  offer Keep only. Listed names and the snippet tab title use the same
  redactor while file operations retain the reviewed identity and version.
- On macOS 27.2.1 arm64, the owned PTY completed commands at 120x32 and
  40x8, restored the drafts with Undo and verified Ctrl+Q and terminal modes.
  The compact review rejected moves of both synthetic files. Its keyboard
  journey and the saved-query mouse replay checked the original bytes and
  the absence of recovery siblings. Renderer and reducer tests exercised
  colour and glyph modes, exact matches and a catalogue response between
  completion clicks.
- The full locked verifier passed 2,878 tests. Live PostgreSQL 18.7 tests
  exercised plain TCP, verified TLS and a native Unix socket. Hosted CI
  and CodeQL evidence is on the delivery pull request.

## Wait for the wide Save frame before quitting (`076` T044) - 5 December 2026

- The first Linux run on `28eeecc` passed the saved-file and editor checks,
  then timed out waiting for Ctrl+Q and terminal restoration. The failed-job
  rerun passed on the same commit.
  [First Linux job](https://github.com/tkomane/ignatius/actions/runs/47497543994/job/145603942514)
  [Rerun](https://github.com/tkomane/ignatius/actions/runs/47497543994/attempts/2)
- The shared VT decoder reproduced the old test accepting a captured 40x8
  frame when asked for 120x32. The fixture now requires the full-width Palette
  button on the same completed frame as the Save default, draft and caret
  before sending Ctrl+Q. It still checks the exact files and terminal modes.
- The first Windows check on PR #267 reached the offline workbench with a
  loopback timeout. ConPTY now matches the connection detail shared by timeout
  and refusal, then requires it to clear when local Help renders. The detail
  matched both captured Windows frames, and the portable driver completed the
  journey through a macOS PTY.
  [Windows startup trace](https://github.com/tkomane/ignatius/actions/runs/47499304683/job/145609486019)
- The focused contract passed in a macOS 27.2.1 arm64 PTY. The full locked
  verifier passed 2,866 tests with PostgreSQL 18.7 over plain TCP, verified
  TLS and Unix socket. All eight locked security gates passed.

## Review occupied saved-query destinations (`076` T043) - 5 December 2026

- On `a37c84d`, one Save at 40x8 immediately replaced an existing synthetic
  query. Save now creates unused names exclusively and updates the unchanged
  version associated with a tab. For an occupied or changed destination, the
  filename review defaults to **Edit name**. Explicit **Replace** checks the
  reviewed file version and editor source. Redacted filenames offer Edit name
  and Close.
- A macOS 27.2.1 arm64 PTY verified mouse Save, keyboard Edit name, saving
  under a new name, and double-click Replace. An external same-length rewrite
  with the previous modification time survived stale confirmation. The new
  review replaced it, leaving the editor text, caret and original draft file
  intact. Ctrl+Q restored the terminal. The same binary saved an unchanged
  associated file directly and reviewed it again after an external edit.
- Focused checks covered a competing publish, an occupied hold, failed
  restoration, hidden paste and the first pointer event after a missed resize.
  The portable ConPTY driver replay passed through a macOS PTY.
- The full locked verifier passed 2,866 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed. Four isolated resource checks passed. The local debug build
  measured 5.55 ms p95 for input, palette and completion and 5.99 ms p95
  for interaction with the 1,000-row grid.
- Reviewed replacement can briefly leave the original name vacant. A failed
  restore or interrupted save can retain the old file in a `.previous`
  sibling. The client reports recovery paths that need inspection.

## Saved-query Open checks the reviewed version (`076` T042) - 5 December 2026

- On `a37c84d`, a macOS PTY opened replacement bytes written after the
  original preview had already been painted.
- The Open picker now carries the resolved path and raw file version from
  its listing. A changed or missing file leaves the draft and caret in
  place and asks the user to reopen the picker. An unreadable listing
  cannot issue a load.
- Focused checks covered uppercase extensions, CRLF bytes, same-length
  changes, wrong paths and unreadable listings. A macOS 27.2.1 arm64 PTY
  replayed a same-length edit with the original modification time at
  40x8, then reopened the new version in a separate tab and restored
  the terminal on quit.
- The full locked verifier passed 2,850 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security
  gates passed.

## Crash recovery after a confirmed checkpoint (`043` T015) - 5 December 2026

- A busy macOS run of the previous contract found the untouched starter
  journal after the test's fixed-delay crash. Delaying the old fixture's
  startup by 2.25 seconds reproduced the same result.
- The owned PTY now waits for the complete editor frame and the exact
  dirty draft to be painted and persisted. It checks the recorded client
  PID against the owned `script` parent before sending SIGKILL. On restart,
  it confirms the painted capsule, Ctrl+Q exit, terminal restoration and
  the exact journal bytes.
- Nine recovery contracts passed on macOS 27.2.1 arm64. The integrated
  journey also passed with an independently recorded 2.25-second delay
  before each of its two PTY launches.
- The full locked verifier passed 2,846 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security
  gates passed.

## Arguments directly in Prepare (`076` T041) - 5 December 2026

- At 40x8 on `48c76de`, adding a table pattern required staging the bare
  command and reopening the command palette to edit its arguments.
- Prepare now shows **Arguments** for catalogue patterns, display settings
  and watch intervals. The field keeps the exact command and destination
  visible. **Stage** writes the full directive in one edit. **Cancel**
  restores the filtered picker and **Run** retains its separate action.
- Focused reducer and rendering checks covered stale source and target,
  confirmed resize, a CRLF watch append at the tab limit, defaults and
  validation. The same pointer region passed at 40x8, 80x8 and 120x32
  across the four colour depths. A long focus-key remap stays visible on
  the selected row when it needs its own space.
- A macOS 27.2.1 arm64 PTY verified the keyboard quoted-pattern and mouse
  watch paths at 40x8, including Cancel, file bytes and terminal
  restoration. The portable driver staged `\x off` through Prepare and
  reached the explicit Help Run and clean Quit through a macOS PTY.
- The full locked verifier passed 2,846 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. The separate debug-build resource
  replay measured 6.63 ms p95 for input and palette and 16.58 ms p95 for
  the 1,000-row grid. Both met the synthetic test's 100 ms ceiling.
  All eight locked security gates passed.

## Guided removal of invalid psql arguments (`076` T040) - 5 December 2026

- At 40x8 on `48c76de`, a trailing `\watch 3601` with one recoverable
  invalid interval showed **No psql command to remove**.
- Guided Remove now reviews a standalone directive or a trailing watch
  with one recoverable invalid argument. Recovery of a trailing watch
  requires a single live watch candidate. Quoted and commented lookalikes
  stay in the SQL. Run retains strict validation.
- Focused tests cover invalid catalogue patterns, toggles and watch
  intervals, ambiguous candidates, exact UTF-8 and CRLF splices and
  preservation of the active watch. A macOS 27.2.1 arm64 PTY verified
  Keep, Remove, Undo, the original file bytes and terminal restoration.
- The first full run exposed the crash-recovery contract's fixed-delay
  race. Delaying the test client's startup reproduced the same untouched
  starter journal. The serial locked verifier passed 2,840 tests with
  PostgreSQL 18.7 over plain TCP, verified TLS and Unix socket. All eight
  locked security gates passed.

## Compact argument resize verification (`076` T039) - 5 December 2026

- The Linux CI run on `e257b34` showed an extra editor line after the
  watch-argument prompt closed. The test used a 37x7 resize frame to check
  input sent separately through the `script` pipe. Delivering Enter after
  the restored frame reproduced the observed result in a controlled PTY.
  [Linux failure](https://github.com/tkomane/ignatius/actions/runs/47481258829/job/145552506432)
- The POSIX PTY now checks the warning, restored field, explicit Apply,
  Undo, Redo and terminal restoration. The corrected journey passed its
  focused macOS 27.2.1 arm64 run and 12 consecutive additional replays.
- The runtime test holds the backend at 36x7 while delivering typing,
  paste, Backspace and Enter. The field stays intact. At 40x8 the first
  Enter observing the resize leaves the prompt open for a new frame,
  and the subsequent Apply updates the draft.
- The exact Linux rerun passed on `e257b34`.
  [Linux rerun](https://github.com/tkomane/ignatius/actions/runs/47481258829/job/145555684320)
- The first full local run timed out on Ctrl+Q in the backend-loss
  journey. The test now waits for the wider retained Results frame
  before sending Quit. Timeout diagnostics report the alternate-screen
  exit and TTY restoration markers. Seven additional live macOS
  PostgreSQL 18.7 Unix-socket runs passed.
- The full locked verifier passed 2,834 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket.

## Guided repair of invalid psql arguments (`076` T038) - 5 December 2026

- At 40x8 on `9fddd47`, `\watch 3601` and an invalid dotted
  catalogue pattern both showed zero matches for **Edit psql arguments**.
- The field now opens when the existing lexer identifies one complete
  invalid argument. It selects the original value and shows the correction
  guidance. Apply validates the candidate with the exact original suffix.
- The 18 focused unit checks, compact PTY and 26 documentation contracts
  passed. Four resource contracts passed. Input, palette and completion
  measured 5.43 ms p95. The 1,000-row grid measured 5.54 ms p95.
- At 40x8 on macOS 27.2.1 arm64, unchanged Apply and a stop alias kept the
  watch field open. A valid interval updated the draft and Undo restored
  the original SQL, spacing and terminator. Ctrl+Q left the file intact.
- On the PostgreSQL 18.7 Unix socket, Apply left Results empty. Explicit
  Run started the repaired watch and displayed `42869`. Dismiss stopped
  the watch and kept the result. Ctrl+Q restored the terminal.
- The Windows journey passed through a macOS POSIX adapter. It applied
  and undid an invalid display argument in a separate tab, then returned
  to the original staged help directive for explicit Run and clean exit.
- The full locked verifier passed 2,833 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket.

## Save confirmation for the reviewed editor (`076` T037) - 5 December 2026

- On `9fddd47`, a held Open result changed the active editor after Save
  proposed `billing/monthly`. Confirming emitted a write request pairing
  that name with `SELECT 2;` from `audit/monthly`. The reproduction
  observed the reducer effect using synthetic SQL.
- Save binds the file name prompt to the active editor tab and revision.
  A different tab or revision closes the prompt and shows **Reopen Save
  query**. The recovery action fits at 40x8 in ASCII.
- The 26 focused unit checks, eight saved-query PTY tests and 26
  documentation contracts passed. The late-load regressions covered a
  different tab with the same revision and a new revision in the same tab.
- A macOS 27.2.1 arm64 PTY saved edited SQL to the selected `billing/monthly`
  entry at 40x8. The `audit/monthly` entry and original editor file kept
  their exact bytes. Ctrl+Q restored the terminal.
- The full locked verifier passed 2,828 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket.

## Guided psql argument editing (`076` T036) - 5 December 2026

- **Edit psql arguments** opens a selected catalogue pattern, display setting
  or watch interval in the current draft. Apply validates the proposed token
  using the execution parser and updates one undoable range. Blank uses the
  command default. Run is a separate action.
- Fourteen focused parser, reducer and widget checks passed. They cover UTF-8,
  CRLF, an asynchronous tab switch with the same revision, the existing paste
  byte limit and complete compact controls in TrueColor, 256, Basic16 and
  no-colour modes.
- Three macOS 27.2.1 arm64 PTY journeys passed. They cover bracketed paste,
  keyboard and mouse, resize below 40x8, Cancel, Apply, Undo and Redo. The
  resize warning now replaces the hidden prompt. The local display grid
  changes only after a separate Run.
- On the private PostgreSQL 18.7 Unix socket, a macOS PTY created two
  temporary tables. Prepare selected the table-list command by intent.
  Apply kept the existing result visible. Run returned just the table
  matching the edited pattern, and Ctrl+Q restored the terminal.
- The Windows guide's Rust driver passed through a macOS POSIX adapter. The
  replay opened and changed a display setting, undid the draft edit, and
  verified a tabular help result, clean Ctrl+Q and exact source file bytes.
- The 38 keymap checks, 26 documentation contracts and four resource
  contracts passed. At p95, the standard input, palette and completion
  loop measured 6.49 ms and the 1,000-row grid measured 7.48 ms.
- The full locked verifier passed 2,826 tests with PostgreSQL 18.7 over plain
  TCP, verified TLS and Unix socket.

## Offline Run discovery for local psql commands (`076` T035) - 5 December 2026

- On `f725de5` at 40x8, selecting Prepare and staging `\?` left
  **Run the whole buffer** with no palette match. The configured F2 key
  opened the local help grid in the same disconnected workbench.
- Discovery now offers Run for accepted standalone help and display
  commands, and for a stop directive while watching. Offline staging
  confirms the draft edit. Query and watch starts use the existing
  connection gates.
- The 22 discovery checks passed. A macOS 27.2.1 arm64 PTY exercised the
  palette and F2 in separate sessions. Both waited for an explicit Run,
  preserved the original dirty tab, caret and file, and restored the
  terminal on Ctrl+Q.
- The first full run caught the compact mouse replay reading an unfinished
  frame and opening the preferences tuner. The POSIX harness now replays
  through the last completed frame. The full locked verifier then passed
  2,809 tests with PostgreSQL 18.7 over plain TCP, verified TLS and Unix socket.

## Compact terminal recovery after connection loss (`076` T034) - 5 December 2026

- The Linux PostgreSQL Unix-socket job now runs the compact backend-loss
  workbench journey through the shared POSIX PTY harness. A workflow contract
  checks that the socket job invokes the named test.
- The test ends its own marked backend during the second statement. At 40x8,
  the workbench shows connection loss and both unknown outcomes. Results
  retains the computed value `271828`. Expanded diagnostics show SQLSTATE
  `57P01`, and Ctrl+Q restores the terminal with the draft file intact.
- All 23 guided PTY tests and 24 workflow contracts passed on macOS 27.2.1
  arm64. The live compact test used a PostgreSQL 18.7 SCRAM Unix socket.
- The full locked verifier passed 2,807 tests with PostgreSQL 18.7 over plain
  TCP, verified TLS and Unix socket.

## Exact psql command matches in Prepare (`076` T033) - 5 December 2026

- An exact catalogue literal ranks ahead of fuzzy matches. On compatible SQL,
  `\watch` selects Append first and keeps standalone preparation available.
  The chosen edit uses the existing preview, destination and undo checks.
- On `50bf15b`, the reducer selected `\dv` for `\d`. An 80x8 macOS
  27.2.1 arm64 PTY also selected `\watch stop` for `\watch`. Both checks
  passed after the ranking fix. The PTY staged `\watch`, returned to the
  original dirty draft and caret, checked the file bytes and restored the
  terminal on Ctrl+Q.
- The five focused Prepare reducer checks and 22 guided PTY contracts passed.
- The full locked verifier passed 2,806 tests with PostgreSQL 18.7 over plain
  TCP, verified TLS and Unix socket. The standalone retry cleared two
  release-contract subprocess failures from the first run. All eight locked
  security gates passed.

## Large-draft editor rendering (`076` T032) - 5 December 2026

- Focused editor frames reuse their syntax tokens for matching delimiters.
  The statement lexer checks leading comments when establishing whether a
  statement is empty, and the column count uses the current line.
- A rendered regression keeps a delimiter inside a dollar quote whose
  opener is above the viewport unhighlighted. A same-length replacement
  highlights the actual pair. The statement tests cover nested leading
  comments and quoted comment delimiters.
- At 120x32, six palette opens and 96 filter inputs used a 1,048,554-byte
  synthetic SQL draft in each macOS arm64 debug build. Median filter render
  time fell from 206.88 ms to 93.85 ms, with p95 falling from 229.39 ms to
  105.76 ms. The measurements cover model-to-frame rendering.
- A private macOS 27.2.1 arm64 PTY compared freshly built debug executables
  using the same draft. Over 12 measured actions per path, median palette
  open fell from 215.91 ms to 101.95 ms and median filter-key latency fell
  from 216.70 ms to 106.30 ms. Filter-key p95 fell from 225.17 ms to
  112.11 ms. Both sessions preserved the fixture and exited on Ctrl+Q
  with the input still open.
- The combined isolated candidate passed 2,223 unit tests, 21 guided PTY
  tests and four resource checks.
- The full locked verifier passed 2,804 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket.

## Remove command eligibility in the palette (`076` T031) - 5 December 2026

- **Remove psql command** stays searchable and shows **No psql command to
  remove** when the execution lexer finds no recognized directive. The
  complete reason fits at 40x8. Enter and double-click keep the filter and
  draft in view. The configured Close key restores the underlying surface.
- Four focused regressions cover recognized directives, quoted or malformed
  candidates, configured bindings and compact rendering. The activation
  reachability fixtures now supply a directive when exercising Remove.
- A macOS 27.2.1 arm64 PTY reproduced the original dismissal and verified
  the new 40x8 keyboard and mouse route. A real trailing watch entered the
  review. The original file bytes survived, and Ctrl+Q restored the terminal.
- The isolated candidate passed 2,221 unit tests, 21 guided PTY tests and
  four resource checks. Input, palette and completion measured 5.09 ms p95.
  The 1,000-row grid measured 5.22 ms p95.
- The full locked verifier passed 2,802 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket.

## Guided commands through Windows ConPTY (`076` T030) - 5 December 2026

- Ordinary Windows pull request and main CI now include a 120x32 ConPTY
  journey using the executable built in that job. The test selects Prepare
  by intent, stages `\?` in a new scratch tab, then exercises the configured
  Keep shortcut, Remove, Undo and explicit Run. A private Windows Job owns
  the bridge worker and product processes.
- A macOS 27.2.1 arm64 PTY run of the same Rust driver confirmed the local
  help result after Run, normal exit with the input stream still open and
  the original `\h` draft preserved byte-for-byte. It rejected an injected
  early Run. The PowerShell launcher parsed successfully.
- The first hosted Windows job compiled the bridge and driver. Ignatius
  refused the worker's redirected stdout. The bridge now requests the
  pseudoconsole's standard handles at launch.
  [First Windows job](https://github.com/tkomane/ignatius/actions/runs/47452751482/job/145458446982)
- The second hosted job reached the interactive workbench and painted the
  connection-failure panel. The screen replay timed out before finding the
  draft row. The replay now handles default erasure, cursor positioning and
  fixed-size wrapping. A failure prints a bounded hex capture of the fixture.
  [Second Windows job](https://github.com/tkomane/ignatius/actions/runs/47454467107/job/145464294478)
- Hosted Windows Server 2025 x64 passed the 120x32 ConPTY journey on the
  final pull-request head and main commit `d450ee2`. The help result
  followed explicit Run. Ignatius exited with code 0 before ConPTY teardown,
  the private job was empty, and the original fixture bytes survived.
  [Pull-request Windows job](https://github.com/tkomane/ignatius/actions/runs/47456662849/job/145471715856)
  [Main Windows job](https://github.com/tkomane/ignatius/actions/runs/47457694262/job/145475205810)
- The final local pre-push verifier passed 2,797 tests with PostgreSQL
  18.7 over plain TCP, verified TLS and Unix socket. All eight locked
  security gates passed.
- W08 Windows Terminal and assistive-technology hand observations remain
  open.

## Prepare PTY waits for compact layout (`076` T029) - 5 December 2026

- The two 80x8 Prepare waits now require the compact Editor header before
  input continues. The test's terminal renderer had replayed both 120x32
  captures at 80x8 and satisfied the old checks. The header distinguished
  the fresh frame in both cases.
- All 20 guided PTY contracts passed in eight consecutive macOS 27.2.1 arm64
  runs after the change. The two Stage actions still use their reviewed
  current or new scratch tab.
- The full locked verifier passed 2,794 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed.

## Idle viewport recovery (`076` T028) - 5 December 2026

- The existing notice tick checks the actual terminal dimensions when the
  event queue is empty. A size change takes the ordinary draw path. Queued
  events take their normal input path before an idle size probe.
- Seven runtime geometry tests, 20 guided PTY contracts and 13 focused
  terminal-restoration contracts passed. The new TestBackend regression
  checks the frame count at a stable size, queued input, the compact Menu,
  notice redraws and the preserved editor draft and caret.
- In an isolated macOS 27.2.1 arm64 PTY with SIGWINCH masked at client startup,
  the previous build emitted no repaint for 1,535 ms after the kernel recorded
  40x8. One cursor key brought up the compact layout. The fixed build painted
  40x8, the 30x6 warning and the restored 120x32 layout in 24, 245 and 257 ms
  respectively, without keys between resizes. Both the normal and masked
  controls kept the draft and caret through the fixed sequence. Ctrl+Q
  restored terminal modes.
- The full locked verifier passed 2,794 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed.
- All four isolated resource contracts passed. Input, palette and completion
  measured 4.52 ms p95 in the debug build. The 1,000-row grid measured
  5.24 ms p95.

## Empty guided picker focus (`076` T027) - 5 December 2026

- Enter with zero matches keeps the filter active in Prepare psql command,
  Saved Queries and Remove Saved Query. A loading saved-query list retains
  the request and typed filter. The saved-query footer offers Close when
  there are no choices and restores Choose when a match appears.
- The pending-listing reducer and rendering regression, 88 palette tests,
  38 footer tests and 20 guided PTY contracts passed. The 40x8 contract
  corrects each filter and completes Stage, Open or Keep, preserving the
  original draft and caret.
- The mouse fixture confirms an input round trip before its first resize and
  waits for the painted command preview to change after each wheel step.
  All 20 guided contracts passed in eight consecutive runs after this change.
- macOS 27.2.1 arm64 PTY captures showed the empty and recovered states
  at 40x8 and the Close-only saved-query footer at 120x32. Keeping
  the reviewed file preserved its original bytes. Normal quit restored
  the alternate screen.
- The full locked verifier passed 2,793 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed.
- All four isolated resource contracts passed. Input, palette and completion
  measured 4.60 ms p95 in the debug build. The 1,000-row grid measured
  5.00 ms p95.

## Complete removal reviews (`076` T026) - 4 December 2026

- Command, saved-query and snippet removal reviews now wrap targets using
  the renderer's grapheme widths. Invisible and oversized graphemes use
  Unicode escapes. Command removal waits for the end of the review, and Move
  waits for the full filename to fit.
- Three reducer and rendering regressions, 274 widget tests and 19 guided
  PTY contracts passed. They cover the exact review gate, original command
  text and caret after Undo, and the reviewed file's original path and
  version. The wrapper tests cover graphemes beyond the renderer's width
  counter.
- macOS 27.2.1 arm64 PTYs confirmed blocked Enter at 40x8, successful command
  removal after scrolling to the end, and the exact saved-query and snippet
  recovery bytes after resizing. Normal quit restored the terminal.
- An isolated GNU Screen 4.00.03 session at 40x8 confirmed blocked Enter, the
  suffix at the end of the review and successful Undo. Its hardcopy garbled
  the Katakana, leaving the full glyph rendering unverified there.
- Printable ASCII uses its one-byte cell widths directly. At 256 KiB, the
  median of five End-key replays was 53 ms with the final debug build, 63 ms
  on the previous main and 240 ms in the first draft of this fix. At 1 MiB,
  the final median was 201 ms and opening the review took about 4 seconds.
- The full locked verifier passed 2,791 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed.
- All four isolated resource contracts passed. Input, palette and completion
  measured 4.67 ms p95 in the debug build. The 1,000-row grid measured
  5.61 ms p95.

## Prepare dismissal at 40x8 (`076` T025) - 4 December 2026

- Prepare shows a complete configured Close shortcut when a long preferred
  key or a footer notice takes up space. A fitting alias can use the footer.
  The picker border carries the shortcut when the footer has no room.
- 27 footer tests, 24 palette tests, 147 layout tests and 18 guided PTY
  contracts passed. They cover the connected search path, a layout notice,
  Unicode widths, an unbound Dismiss and the mouse Close control.
- macOS 27.2.1 arm64 PTYs showed `Ctrl+E Close` in the footer and
  `[Ctrl+Alt+Shift+PageDown] Close` in the border. Each stayed visible after a
  no-match filter hid Stage. Pressing the displayed key returned to the dirty
  draft at its earlier caret. Normal quit restored the terminal.
- The full locked verifier passed 2,784 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  passed.
- All four isolated resource contracts passed with debug symbols omitted to
  fit the SSD. In that unoptimized build, input, palette and completion
  measured 3.42 ms p95. The 1,000-row grid measured 4.35 ms p95.

## Compact saved-query choices (`076` T024) - 4 December 2026

- At 40x8, Saved Queries keeps room for two choices and gives their names the
  space used by the repeated category. Long names show both ends. The title
  fits complete instructions, and filtering still uses the full name.
- 24 palette widget tests and 17 guided PTY contracts passed. They cover
  matching painted rows to pointer targets, highlights over combining
  characters, and a full filename suffix after halfwidth Katakana.
- A macOS arm64 ASCII PTY at 40x8 showed both reconciliation queries before
  activation. Down and Enter opened the west query in a new tab, and the
  earlier draft and caret were still available. A separate capture checked
  the selected SQL preview after resizing to 120x32 and search by the hidden
  middle of an abbreviated name after resizing back.
- The full locked verifier passed 2,781 tests with PostgreSQL 18.7 over
  plain TCP, verified TLS and Unix socket. All eight locked security gates
  and four isolated resource contracts passed. Input, palette and completion
  measured 4.39 ms p95. The 1,000-row grid measured 6.20 ms p95.

## Named prompt keys (`076` T023) - 4 December 2026

- The T022 Save prompt advertised Esc at 40x8 while Ctrl+E was the configured
  dismissal key. Named prompts now show the active confirmation
  and dismissal keys in the border and preserve room for the input and note.
- 39 overlay tests, 146 layout tests and 16 guided PTY contracts passed. They
  cover long and short Rename aliases, a remapped Save dismissal, an actual
  Cancel fallback for Jump to line and both dismissal routes unbound.
- An offline macOS arm64 ASCII PTY at 40x8 showed `[Enter] Save`,
  `[Ctrl+E] Cancel` and `Name: ops/monthly`. Ctrl+E dismissed the prompt and
  preserved the editor draft and the saved file. Ctrl+Q restored the terminal.
- The full locked verifier passed 2,777 tests using disposable plain TCP,
  TLS and Unix socket fixtures.
- All eight locked security gates and four isolated resource contracts
  passed. Input, palette and completion measured 5.99 ms p95. The
  1,000-row grid measured 6.65 ms p95.

## Save defaults in the editor (`076` T022) - 4 December 2026

- An offline PTY on `703b414` opened the selected saved query beside a dirty
  draft. The editor showed a generated buffer title, and the Save prompt
  exposed the name it would use.
- The idle editor border now shows the active tab's **Save default**. Long
  names can use **Save default set**. The cue uses the existing border and
  yields to running-query controls and layout notices.
- 40 editor tests and 16 guided PTY contracts passed. The new PTY case opens
  `ops/monthly.sql`, switches between the loaded tab and the earlier draft,
  and checks that Save uses `ops/monthly`. Moving the library file preserved
  the open copy's text and default. Ctrl+Q restored the terminal.
- Separate offline macOS arm64 ASCII PTYs at 40x8 and 120x32 verified the
  border caption, draft switch and identical Save prefill.
- The full locked verifier passed 2,775 tests over disposable plain TCP,
  TLS and Unix socket fixtures. All eight locked security gates and four
  isolated resource contracts passed. Input, palette and completion measured
  4.56 ms p95. The 1,000-row grid measured 4.96 ms p95.

## Data rows in compact Results (`076` T021) - 4 December 2026

- A typed SELECT on `703b414` showed its column name at 40x8 and hid its
  numbered data row. Results now defers optional grid details when the
  column names and a value can fit after warnings and notices. Painting,
  paging and mouse targeting use the same row allocation.
- 146 layout tests and 48 Results tests passed. They cover both densities,
  paging, mouse header and cell targets, the scrollbar, retention warnings,
  notices and restoration of the ordinary grid on resize.
- Two macOS 27.2.1 arm64 PTYs used PostgreSQL 18.7 over a private Unix
  socket. At 40x8 the ordinary SELECT showed its numbered `271828` row.
  The interrupted batch showed the same completed row alongside connection
  loss, the unknown query outcome and the unknown transaction state.
- The full locked verifier passed 2,772 tests with disposable plain TCP,
  TLS and Unix socket fixtures.
- All eight locked security gates and four isolated resource contracts
  passed. Input, palette and completion measured 4.53 ms p95. The
  1,000-row grid measured 4.99 ms p95.
- PR #242 merged as `c559761`. All 17 executed CI jobs and all three CodeQL
  analyses passed on the merge commit. Reviewed PostgreSQL fixture drift was
  conditionally skipped. The matching local tracked tree passed the focused
  layout and Results tests and both live 40x8 PTYs.
  [CI](https://github.com/tkomane/ignatius/actions/runs/47398207985)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/47398208002)

## Connection loss and retained results (`076` T019-T020) - 4 December 2026

- On `703b414` and `2e48e9c`, the 40x8 workbench could read Ready after
  losing the connection. Losing it during statement two discarded the
  completed prefix and left the previous result on screen.
- The workbench now accepts the loss outcome for the current connection and
  job before retiring server-bound state. It preserves completed batch results
  and any delivered diagnostic. A lost retained-result refresh preserves the
  previous snapshot, filter and selection. The query outcome stays unknown.
- 412 reducer tests and 592 UI tests passed. The full locked verifier passed
  2,769 tests with disposable plain TCP, TLS and Unix socket fixtures. The
  database contract verified that the completed prefix ran once and the
  suffix did not run.
- All eight locked security gates and four isolated resource contracts
  passed. Input, palette and completion measured 4.51 ms p95. The
  1,000-row grid measured 4.96 ms p95.
- Two live macOS arm64 PTYs used a private PostgreSQL 18.7 Unix socket. An
  independent observer waited for PgSleep on the exact fixture PID before
  ending it. The ordinary batch kept `271828`. A refresh kept the prior
  `314159` snapshot. Expanded diagnostics showed SQLSTATE `57P01` in both
  cases. The 40x8 ordinary batch showed Connection lost, the unknown query
  outcome and Transaction state unknown. Both PTYs restored the terminal.
- PR #241 merged as `ddb8120`. All 17 executed CI jobs and all three CodeQL
  analyses passed on the merge commit. Reviewed PostgreSQL fixture drift was
  conditionally skipped. The matching local tracked tree also passed the
  focused reducer and UI tests and both live recovery PTYs.
  [CI](https://github.com/tkomane/ignatius/actions/runs/47394255627)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/47394255544)

## Saved-query review keys (`076` T018) - 4 December 2026

- An offline 40x8 PTY on `703b414` showed the exact saved-query target and
  both choices while hiding the configured Close key and selected Move key.
  The compact review now shows Close in the border and the active key on the
  selected Keep or Move row. It clears the exposed workbench margins while
  the review fills the height.
- 21 palette unit tests and 15 guided PTY contracts passed. The tests cover
  remapped dismissal, mouse Close, resize before Move, exact source bytes,
  stale-file refusal and the recoverable `.removed` sibling.
- Separate offline macOS arm64 ASCII PTY captures at 40x8, 80x8 and 120x32
  verified the complete target and keys. Dismissal preserved the file. Move
  preserved the editor draft, moved only the selected fixture and kept its
  original bytes. Ctrl+Q restored the terminal.
- The full locked verifier passed 2,765 tests with disposable plain TCP, TLS
  and PostgreSQL 18.7 Unix socket fixtures. All eight locked security gates
  passed. The local compiler was Homebrew Rust 1.100.1.
- Four isolated resource contracts passed. Input, palette and completion
  measured 4.66 ms p95. The 1,000-row grid measured 5.00 ms p95.
- PR #240 merged as `7defae8`. All 17 executed CI jobs and all three CodeQL
  analyses passed on the merge commit. The reviewed PostgreSQL fixture drift
  job was conditionally skipped. The corresponding local tracked tree passed
  21 palette tests, 15 guided PTY contracts and the offline rendered replay.
  [CI](https://github.com/tkomane/ignatius/actions/runs/47389872461)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/47389872425)

## Visible Cancel while a query runs (`076` T017) - 4 December 2026

- The compact workbench now keeps a complete active Cancel key visible at
  40x8. It reserves a fitting alias beside status, elapsed time and transaction
  state. When the footer is full, Cancel appears on a pane border. Required
  layout feedback keeps its own caption when a long key needs more space.
- The ordinary Cancel cue disappears when cancellation is requested. The
  pending status and existing reducer distinguish a request from PostgreSQL's
  confirmation. The retryable benchmark control keeps its own input route.
- 589 UI tests, 20 discovery tests and 12 guided PTY contracts passed. The
  compact regression checks shorter aliases, two fitting border captions,
  overlay input ownership and a pending request that emits one effect.
- Five macOS arm64 PTY cases used PostgreSQL 18.7 over a private Unix socket.
  F2 and Ctrl+E cancelled a synthetic query after the server reported PgSleep.
  An explicit read-only transaction required ROLLBACK. Each case recovered
  the same backend PID. The long Ctrl+Alt+Shift+Backspace cue and layout
  notice appeared together at 40x8. That case cancelled through the palette.
- The full locked verification suite passed 2,761 tests with plain TCP,
  TLS and Unix socket fixtures. All eight locked security gates passed. Four
  isolated resource contracts passed, with 4.61 ms p95 for input, palette and
  completion and 5.13 ms p95 for the 1,000-row grid.
- PR #239 merged as `356ea0c`. All 17 executed CI jobs and all three CodeQL
  analyses passed on the merge commit. The reviewed PostgreSQL fixture drift
  job was conditionally skipped. Five disposable macOS arm64 cancellation PTYs
  also passed against the matching local tracked tree.
  [CI](https://github.com/tkomane/ignatius/actions/runs/47385105555)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/47385105199)

## Compact command palette controls (`076` T016) - 4 December 2026

- On `b206134` the open Command palette covered both workbench rails at 40x8.
  Ctrl+E still dismissed it after remapping Close, while the visible instructions
  could name Escape or obscure the active key.
- The command palette now fits between the workbench rails. Help and Notice
  Details keep their place in the input stack. A missing footer shortcut appears
  as a complete key beside the matches. The filter and one matching row or
  the complete empty message stay visible at 40x8.
- 211 layout, palette and footer unit tests and 12 guided PTY contracts passed.
  Offline ASCII PTYs verified selection, remapped dismissal, resize down to
  36x7 and recovery in TrueColor, 256 colours, 16 colours and `NO_COLOR`.
  In a stacked keyboard-only PTY, Close returned from Commands to Help and
  then from Help to the unchanged editor.
- On a macOS arm64 PTY with PostgreSQL 18.7 over a private Unix socket,
  Commands kept the workbench rails from both the Editor and retained Results.
  The Prepare picker opened from the filtered command. Ctrl+E returned to the
  original draft and the retained synthetic result remained visible.
- The four isolated resource contracts passed. Input, palette and completion
  measured 4.42 ms p95. The 1,000-row grid measured 5.53 ms p95. All eight
  locked security gates passed.
- The locked verification suite passed 2,760 tests with disposable plain TCP,
  TLS and Unix socket fixtures.
- The mouse completion PTY test now waits for the settled offline workbench and
  the actual SET cell before clicking. The six-test editor contract passed
  five consecutive runs with six test threads.
- The first Linux run on merge commit `81acb2c` timed out in the stale-snippet
  review. The title and filename could satisfy the test before the compact
  frame painted, leaving Enter to observe the resize. The test now waits for
  the full 40x8 review border and Move key before confirming. All 12 guided
  PTY contracts passed five consecutive runs with 12 test threads.
  [Linux job](https://github.com/tkomane/ignatius/actions/runs/47360518653/job/145136462048)
- PR #238 merged as `703b414`. On that commit the Linux log records both the
  repaired snippet contract and the compact command palette contract. All
  17 CI jobs that ran and all three CodeQL analyses passed. The reviewed
  PostgreSQL fixture drift job was conditionally skipped.
  [CI](https://github.com/tkomane/ignatius/actions/runs/47368542621)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/47368542618)
- T017 tracks the running-query footer, where the search path can crowd out
  Cancel at 40x8. [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Keyboard-only command palette entry (`076` T015) - 4 December 2026

- On `08166bf`, remapped Ctrl+E opened the palette at 40x8. The shortcut was
  absent from the keyboard-only footer in the Editor and retained Results.
- The idle footer now keeps one complete **Palette** hint beside status and
  transaction state. It tries fitting direct aliases in configuration order,
  then a working chord. The search path yields if it crowds the key. The
  chord guide omits the Palette continuation when that key is rebound.
- The 38 keymap tests, 25 footer tests and 11 guided PTY contracts passed.
  The rendered shortcut fit at 40x8 and 80x8 in ASCII with TrueColor,
  256 colours, 16 colours and `NO_COLOR`. The 40x8 workbench also opened it
  through F2 and the remapped F4 p chord. The resize warning took priority
  below the minimum.
- On a macOS arm64 PTY with a native PostgreSQL 18.7 Unix socket, Ctrl+E
  opened the palette from the idle Editor and from retained Results at 40x8.
  The returned row survived dismissal. Ctrl+Q restored the terminal.
- The isolated resource contract passed all four scenarios. Input, palette and
  completion measured 4.83 ms p95. The 1,000-row grid measured 5.66 ms p95.
  Both used the existing 100 ms budget.
- Locked repository verification passed with disposable plain TCP, TLS and
  Unix socket fixtures. All eight locked security gates passed.
- The open command palette can cover the dismissal hint in the 40x8 Editor.
  Escape still dismisses it. T016 tracks preserving the footer while the
  palette owns input. [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Visible keys for guided psql editing (`076` T014) - 4 December 2026

- On `8ebf7bd`, the 40x8 keyboard-only prepare and removal panels accepted
  Enter while neither panel showed the key. With dismissal remapped to
  Ctrl+E, Keep still preserved the directive.
- Prepare now shows the active **Stage** key with an available edit. The
  removal review shows **Remove command** only when the final directive row
  is visible and the editor is current. **Keep** displays the active
  dismissal key. A stale review offers reopening, and its warning row has
  no pointer action.
- Seven guided reducer tests, 43 palette and footer tests, and ten guided
  PTY contracts passed. At 40x8 and 80x8 the action cues fit in ASCII
  TrueColor, 256 colours, 16 colours and `NO_COLOR`. The checks cover an
  unmatched search, a full tab bar, a long dismissal key, stale edits, a
  wrapped review, undo and terminal restoration.
- In a mouse-disabled macOS arm64 PTY on a native PostgreSQL 18.7 Unix
  socket, Enter staged `\du`, Ctrl+E kept it, and Enter removed it in a fresh
  review. Undo restored the exact command. Ctrl+R returned the synthetic
  role and Ctrl+Q restored the terminal.
- The locked verification suite passed with disposable plain TCP, TLS and
  Unix socket fixtures. All eight locked security gates passed.
- The first hosted Linux run on `4fedf55` timed out at the test's first
  Ctrl+P. The test sent it immediately after `stty` resized the PTY. The
  follow-up waits for the disconnected workbench and the compact editor to
  draw before sending that key. It also waits for the full removal notice
  after expanding the editor. [Initial Linux job](https://github.com/tkomane/ignatius/actions/runs/47340024537/job/145065163387)
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Selected psql command destinations (`076` T013) - 4 December 2026

- On `9bc2821`, the picker showed a generic new scratch-tab note at 40x8 and
  80x8 while the selected `\watch` appended to the current editor.
- The picker now shows the selected literal and its destination together. It
  identifies when a new command needs a free tab. Enter that discovers a resize
  lets the new frame draw first, and an editor association that changes the
  destination requires a fresh selection.
- Four focused reducer tests and nine guided PTY contracts passed. The full
  preview fit at 40x8 and 80x8 in ASCII TrueColor, 256 colours, 16 colours and
  `NO_COLOR`. The checks also covered keyboard-only operation, a resize below
  the minimum, exact staging, undo and terminal restoration.
- A macOS arm64 PTY double-clicked the watch choice on a PostgreSQL 18.7 Unix
  socket. The edit stayed in the existing SQL tab and left the results empty
  until Ctrl+R. The second 2-second tick returned `314159`. The stop chord
  ended the watch and Ctrl+Q restored the terminal.
- The locked verification suite passed with disposable plain TCP, TLS and
  Unix socket fixtures. All eight locked security gates passed.
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Mouse route through guided psql editing (`076` T012) - 4 December 2026

- On `e7038ec`, the 120x32 footer Palette hint and the 70x14 picker Close
  hint were inert when clicked. At 40x8 the workbench lacked a visible Palette
  hint in the reproduced state.
- The workbench header now has a clickable Palette control, called Menu at
  the narrowest widths. Pickers show a clickable Close control. Click Keep
  in the guided psql removal review to preserve the directive. The palette
  offers Undo and Redo when the focused buffer has matching history.
- 81 focused palette tests, 140 layout tests and eight guided PTY contracts
  passed. At 40x8 the Staging, read-only and failed-transaction labels all fit
  with Menu. Resize and catalogue invalidation regressions require a painted
  control before dispatch. The pointer controls worked at four colour tiers.
  With mouse capture off, the keyboard route remained available.
- In a macOS arm64 PTY on a native PostgreSQL 18.7 Unix socket, mouse input
  opened the palette, staged `\du`, kept it once, removed it and undid the
  remove. Ctrl+R returned the fixture role after those edits. The same
  journey checked terminal restoration, and two README captures show the
  new Palette and Close controls.
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Guided command picker mouse navigation (`076` T011, `012` T048) - 4 December 2026

- A 70x14 ASCII PTY on `bdb431a` ignored wheel input in the psql picker.
  Clicking a visible sequence command in a scrolled list moved it away from
  the pointer before the second click could accept it.
- The command palette and psql picker now move up to three matches per wheel
  notch. The step fits the visible list in both pickers and SQL completion so
  each candidate remains reachable when they can display just one or two rows.
  Clicking selects the painted row in place. Double-click stages that command
  through the same edit as Enter. Scrolling and resizing clear pending clicks.
- At 36x7, the resize warning stays visible and the picker pauses. The
  selection resumes at the supported size. Escape and Ctrl+Q still work.
- 46 focused palette tests and seven guided PTY contracts passed. The compact
  journey passed in TrueColor, 256 colours, 16 colours and without colour.
  A wider split preview and a keyboard-only session with mouse capture
  disabled also passed. The PTY checked exact staging, undo and terminal modes.
- 81 focused completion tests passed. A 60x20 ASCII PTY moved from `ADD` to
  `ALL` with either Down or a wheel notch. At 40x8, a wheel notch in the psql
  picker moved from the watch template to `\d`.
- On a native macOS arm64 PostgreSQL 18.7 socket, mouse input staged `\du`,
  removed it and restored it with undo. The grid stayed empty until Ctrl+R
  returned the fixture role. Ctrl+Q restored the terminal from the workbench
  and from the 36x7 resize warning in separate PTYs.
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Mouse selection in SQL completion (`012` T047) - 4 December 2026

- An ASCII PTY on `9c4b663` displayed `SET`, yet clicking that row and
  pressing Enter inserted the previously highlighted `SELECT`. The same
  sequence on the candidate inserted `SET` in TrueColor, 256 colours,
  16 colours and with colour disabled.
- One click selects a painted row, even in a scrolled popup. Double-click
  accepts it in one undoable edit. The wheel moves the selection inside the
  popup. Resizing or refreshing candidates requires a fresh click sequence.
- Busy redraws previously counted a 270 ms double-click interval twice.
  Pointer timing now comes from the terminal input thread. The regressions
  cover busy ticks, queued reports, compact and hidden popups, and the first
  input after a resize or namespace change.
- The real macOS arm64 editor PTY selected `SET` without changing the draft,
  accepted it on double-click and restored the prefix with one undo. Ctrl+Q
  exited and released SGR mouse capture.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)

## Completion follows the query backend's schema order (`012` T043/T044) - 4 December 2026

- The earlier plain candidate offered columns from a cached table while
  an implicit system or temporary relation owned the name. Selecting a
  wrong column produced SQLSTATE `42703`. In the workbench, a dedicated
  catalogue also left two known relations unresolved even when the query
  backend's idle search path selected one.
- Completion now ranks names using one idle observation on the query
  backend. It uses the first relation in the effective schema order and
  includes the session's temporary relations. Workbench results expire when
  user SQL advances the backend revision. The editor can ask for schema
  qualification until current evidence arrives.
- The focused plain client executed the selected columns after an idle path
  change, `SET LOCAL` and rollback, and a temporary table shadowed its
  persistent namesake. PostgreSQL 18.7 passed on plain TCP and verified TLS.
- macOS arm64 workbench PTYs on both transports observed the separate
  catalogue connection. They chose the correct column at startup and after
  an idle path change, preserved transaction isolation setup during deferral,
  and recovered after rollback. The footer also reconciled the declared path
  after rollback and retained a committed palette change (Feature 072 T009).
  A separate plain TCP PTY held the old observer's final ReadyForQuery during
  a dedicated catalogue reload. Ctrl+C withdrew the queued INSERT before
  submission with no server cancellation request. After release, the new
  observer ran, the witness table remained empty, and terminal modes restored.
  The plain and one-shot CLI interrupt contracts waited for PostgreSQL to
  confirm the active statement before sending SIGINT. Both passed on plain
  TCP and verified TLS.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)

## Search-path editor preserves transaction setup (`072` T008) - 4 December 2026

- The catalogue candidate reproduced a first-query failure after a live
  search-path change. The workbench reported the new path in an active
  transaction, then a separate `SET TRANSACTION` failed. Direct PostgreSQL
  controls reproduced SQLSTATE `25001` with the original read-back.
- The editor reads back the setting with `SHOW search_path` under the user
  SQL gate. The live session test verifies the quoted path, the open
  transaction, a separate isolation change, and restoration on rollback.
- macOS arm64 PTYs on plain TCP and verified TLS against PostgreSQL 18.7
  observed `SHOW search_path` on the query backend, read back `serializable`
  after the separate isolation change, then recovered the server's original
  path and `read committed`. Both PTYs restored terminal modes.
- This check also identified the stale footer after rollback. T009 covers
  footer reconciliation in the query backend observation above.
  [Feature 072 tasks](../specs/072-session-search-path-and-idle-tx-timeout/tasks.md)

## Keep the resize warning visible (`001` T064) - 4 December 2026

- The catalogue candidate from PR #226 reproduced a hidden chord at 30x6.
  A pending guide covered the warning after shrinking, and pressing `Ctrl+K`
  again at 30x6 also covered it. The warning reported 80x24 for the full layout.
- The resize warning now reports the 40x8 usable minimum and shows
  `ignatius query`. Shrinking clears the pending chord. The guide can be opened
  again after widening, and the quit key remains available throughout.
- An offline macOS arm64 PTY kept all three warning lines visible, resumed
  typing after widening, opened a fresh guide at 40x8, and exited on one
  `Ctrl+Q` at 30x6. The terminal restored cursor, mouse, bracketed paste and
  alternate-screen modes. The editor PTY contract also checked that Enter
  accepts a completion only once its candidate is visible.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)

## Catalogue reads preserve transaction setup (`012` T046) - 4 December 2026

- On `da27b5e`, cold plain completion and a workbench reload on a shared
  backend occupied the first-query boundary after `BEGIN`. PostgreSQL 18.7
  rejected the next `SET TRANSACTION` with SQLSTATE `25001`.
- The shared workbench connection now checks `ReadyForQuery` under the user
  SQL gate and defers tree and completion reads until idle. It retains the
  previous snapshot and allows a deferred tree group to be retried directly.
  Cancelling a job queued behind a catalogue read withdraws it before sending
  SQL or recording history. Cold plain completion offers keywords and retries
  catalogue acquisition on an explicit `\complete` after the session is idle.
- On plain TCP and verified TLS to PostgreSQL 18.7, the focused regressions
  confirmed that `SET TRANSACTION` still works after deferral and that a
  queued query can be withdrawn while a catalogue read holds the gate.
  macOS arm64 PTYs on both transports verified one- and two-backend roles.
  The shared route retained cached completion at 60x20 and loaded new
  objects after rollback. The dedicated route loaded the same kind of new
  objects during `BEGIN`. Both routes read back `serializable`, then
  recovered `read committed` and restored terminal modes on exit.
- Separate workbench PTYs cancelled an active statement on both transports,
  showed SQLSTATE `57014` and executed a recovery query on the same connection.
- T043/T044 carry the effective namespace evidence above.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)

## Ctrl+Q exits from the chord guide (`001` T063) - 4 December 2026

- On `7c70b4f`, the pending chord consumed the first `Ctrl+Q`. The
  reducer returned no quit effect, and an owned PTY timed out after the
  guide rendered and received the key.
- The configured quit action now uses ordinary dispatch after the chord
  clears. Escape dismisses the chord and keeps the underlying help open.
  The reducer tests retain the independent Unix SIGTERM check.
- All 13 local terminal contracts passed. The chord PTY sent one
  `Ctrl+Q` and verified normal exit, the before-and-after `stty`
  settings, and restoration of the acquired terminal modes.
- macOS arm64 PTYs on verified-TLS PostgreSQL 18.7 also exited from the
  visible guide with one press. This passed in ASCII at 60x20 with
  TrueColor, 256 colours and Basic16, and at 40x8 with `NO_COLOR`.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)

## Join completion inserts the selected source (`012` T045) - 4 December 2026

- On `434794c`, both numbered choices for a shared `JOIN ... ON` column
  inserted the same bare name and PostgreSQL returned SQLSTATE `42702`.
  Workbench and plain completion now show and insert the selected qualifier.
  A `USING` list offers unused shared names. A `USING` or `NATURAL JOIN`
  offers the merged output when its bare name is unique.
- The plain regression executed both numbered choices and returned distinct
  rows on plain TCP and verified TLS against PostgreSQL 18.7. Both full
  outer joins returned the unmatched right-hand key and row.
- macOS arm64 PTYs connected over verified TLS to PostgreSQL 18.7. The
  captured ASCII menus showed both names at 60x20 in TrueColor, 256 colours
  and Basic16, and at 40x20 with `NO_COLOR`. In all four modes one undo
  restored the exact draft and caret, choosing the right source returned
  customer `10483`, and Ctrl+Q restored the terminal.
- A separate plain-mode test showed that the first `\complete` after
  `BEGIN` loads the catalogue on the user session. PostgreSQL rejected
  the subsequent `SET TRANSACTION` with SQLSTATE `25001` on both
  transports. T046 covers catalogue isolation and T043/T044 cover effective
  namespace binding.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)

## Transaction status preserves isolation setup (`001` T062) - 4 December 2026

- On `5c29355`, the plain client received SQLSTATE `25001` when it submitted
  `SET TRANSACTION ISOLATION LEVEL` immediately after `BEGIN`. PostgreSQL 18.7
  accepted the same sequence in psql. The client's transaction-state SELECT
  had occupied the transaction's first-query boundary.
- Transaction status now comes from the query backend's `ReadyForQuery`
  response to an empty Query. This preserves the first-query boundary and
  reports idle, open, failed and unavailable states through the existing UI.
- The plain regression failed before the fix and passed on both TCP transports.
  macOS arm64 PTYs on plain and verified-TLS PostgreSQL 18.7 submitted `BEGIN`,
  `SET TRANSACTION`, the isolation read-back and `ROLLBACK` separately. Both
  rendered the active transaction and the `serializable` value, recovered the
  session default and restored the terminal. A second TLS session imported the
  exact repeatable-read snapshot exported by the first session.
- Fresh ASCII PTY frames kept `In transaction` visible in TrueColor, 256
  colours and Basic16 at 60x20, and in `NO_COLOR` at 40x8. The read-back,
  rollback and Ctrl+Q restoration passed in each mode.
- Seven focused TLS contracts passed for cancellation, SQLSTATE retention,
  failed transactions, rollback and loss of the backend. Four resource and
  recovery contracts passed. Local debug p95 was 4.48 ms for input, palette and
  completion and 5.57 ms for the 1,000-row grid.
- The locked workspace verifier passed against plain and verified-TLS
  PostgreSQL. The Unix-socket fixture URI was unset locally. All 16 still
  buffers and 151 motion frames matched the README gallery captures.
- PostgreSQL 18.7 reported `SET LOCAL search_path` and its rollback through
  `ParameterStatus`. A temporary relation changed the effective namespace order
  while the declared setting stayed the same. `SHOW search_path` preserved the
  first-query boundary. A `current_schemas` read inside a rolled-back savepoint
  occupied it. Forced overlap with shared metadata on the query backend and
  effective-path completion remain open.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)
  [Completion tasks](../specs/012-schema-completion/tasks.md)

## Saved SQL removal checks the reviewed version (`076`) - 4 December 2026

- Saved-query and snippet listings bind confirmation to the exact file bytes,
  including content outside the visible preview. If the version changes,
  the notice asks for a fresh review and the file stays in the library.
- The move verifies the `.removed` copy and preserves an occupied recovery
  path. If a late change prevents verification, the move tries to restore the
  original name while it is vacant. Focused recovery cases exercised both a
  successful restore and a concurrent source that blocked it.
- Six macOS arm64 PTY contracts and seven snippet contracts passed. Both
  removal journeys rejected replacements whose size and modification time
  matched the reviewed file. Fresh reviews moved the exact replacement bytes.
  The 40x8 window showed the full retry notice in both libraries.
- Separate macOS arm64 PTYs connected to PostgreSQL 18.7 over `verify-full`
  TLS. The reviews, retry notices, exact recovered bytes and terminal
  restoration passed in ASCII with TrueColor, 256 colours and Basic16 at
  60x20, and with `NO_COLOR` at 40x8.
- The four synthetic resource and recovery contracts passed. Local debug
  p95 was 4.56 ms for input, palette and completion and 4.95 ms for
  interaction at the 1,000-row grid cap.
- The locked verifier passed with plain and verified-TLS PostgreSQL. The
  local Unix-socket fixture URI was unset. The 16 still buffers and 151
  motion frames matched the README gallery captures byte for byte.
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Guided command removal reviews the full directive (`076`) - 4 December 2026

- The command review wraps the display-safe directive. A long review scrolls
  and exposes **Remove command** with the final rows. The active cancel
  binding remains visible inside the review. The first activation after an
  input-detected resize draws the new frame before accepting another action.
- Removal keeps the caret in the remaining SQL, preserves line endings,
  and uses one undo step. Reducer checks covered caret positions before,
  within and after the removed span, as well as undo, redo, wheel, mouse
  selection and resizing.
- Four real macOS arm64 PTY contracts passed. The watch removal accepted
  the next keystroke at the original SQL position. At 40x8, Enter waited
  for the final wrapped row, and removing the directive left the loaded
  source file intact. Escape, undo and Ctrl+Q completed their respective
  review, editor and terminal journeys.
- Separate real PTYs against verified-TLS PostgreSQL 18.7 showed the
  blocked and ready compact reviews in TrueColor, 256 colours, Basic16
  and `NO_COLOR`. A 30x6 ASCII PTY withheld activation across three Enter
  presses and restored the review at 40x8. The 16 still buffers and 151
  motion frames matched the README gallery capture byte for byte.
- All four resource and recovery contracts passed. The synthetic local
  debug run measured p95 of 4.43 ms for input, palette and completion
  and 5.19 ms for the grid at the 1,000-row retention cap. The locked
  verifier and all eight security gates passed. Live database tests used
  plain and verified-TLS PostgreSQL. The local Unix-socket fixture URI was
  unset.
- The T009 verification also found that saved-query and snippet confirmations
  moved replacement files when the file changed at the reviewed path. T010
  covers the subsequent fix and retry checks.
  [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)

## Column completion follows the named relation (`012`) - 4 December 2026

- The `d058379` plain client offered the same column for two names that
  differed in quoted case. It also used catalogue order for a bare relation
  when PostgreSQL's active path chose the other schema.
- Alias-qualified and bare column completion now share exact schema and
  relation binding. Comments preserve the binding, CTEs keep their scope,
  and schema-qualified column references distinguish same-named join inputs.
  When the snapshot shows multiple possible identities, completion asks for
  the schema and withholds those columns.
- The 56 focused library tests, five editor contracts, 13 live plain-mode
  contracts and four resource and recovery contracts passed. The local
  synthetic debug run measured p95 of 4.66 ms for input, palette and
  completion and 7.08 ms for interaction at the 1,000-row grid cap. The
  16 still buffers and 151 motion frames matched the README gallery capture.
- A macOS arm64 PTY rendered the qualification hint at 60x20, accepted
  the column from the explicitly named schema, and returned the expected
  fixture row over verified TLS on PostgreSQL 18.7. Ctrl+Q restored the
  alternate screen.
- The full locked verifier and all eight security gates passed locally.
  The PostgreSQL fixture ran over plain TCP and verified TLS. The local
  Unix-socket fixture URI was unset.
- PostgreSQL 18.7 reported effective namespaces in the same SELECT as the
  existing transaction timestamp expression. The probe observed the order
  after `SET LOCAL`, its restoration on rollback and a temporary namespace
  taking precedence. T043/T044 wired those observations into both completion
  routes. [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- A rolled-back ACL probe with a synthetic role rejected a `CASE`-guarded
  `current_schemas(true)` projection and left the transaction failed. After
  rollback to the fixture savepoint, the state-only probe still reported an
  open transaction. Namespace capture needs error isolation from the
  transaction-state probe.

## Completion at the caret and after resize (`012`) - 4 December 2026

- Completion matches the prefix up to the caret and replaces the whole word or
  quoted identifier. Database object choices insert the quoted schema and name
  when the editor has no schema qualifier. Plain mode asks for the list number
  when a name matches several candidates.
- A comment beside a schema dot preserves the typed qualifier. Alias
  completion keeps exact lookup for quoted relation names containing a
  dollar sign.
- The completion row must be visible before Enter can apply the selection.
  Enter that first observes a resize leaves the draft alone while the new frame
  draws. The selected candidate and caret survive a shrink and restore.
- The 52 focused library tests and five editor contracts passed. The two review
  regressions failed on the first PR head and passed after the fixes. Rendered
  macOS arm64 PTY frames at 120x32, 60x20 and 30x6 showed compact reflow,
  hidden Enter preserving the draft, visible acceptance and a single undo
  restoring both text and caret. With two same-named relations in disposable
  PostgreSQL 18.7, plain mode asked for a number and selected the second
  relation by number. The fixture transaction rolled back.
- Four resource and recovery contracts passed. On the local synthetic debug
  run, p95 was 4.38 ms for input, palette and completion, and 5.17 ms
  for grid interaction at the 1,000-row cap. Physical Warp key delivery
  remains open. [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- Local `xtask verify` and all eight `xtask security` gates passed. The
  verifier used PostgreSQL 18.7 over plain TCP and verified TLS. The local
  Unix-socket fixture URI was unset.
- Regenerated 16 showcase still buffers and 151 motion frames. All matched
  the buffers used for the 1 December README gallery.
- The first hosted dependency audit rejected yanked `pin-project-lite`
  0.2.17. Cargo resolved the targeted lockfile update to registry-verified
  0.2.19. [Hosted dependency audit](https://github.com/tkomane/ignatius/actions/runs/47251584096/job/144768389516)

## README workbench showcase - 1 December 2026

- The showcase renders the first-run tuner review, a `\d` command prepared in
  the editor, and the Complete popup reached through `Ctrl+K` then `Space` with
  automatic completion off. The Atelier tree shows schema braces and the
  numbered-list glyph beside the sequence group and entry.
  [Workbench tour](reference/workbench-tour.md)
- Regenerated 16 stills, six animations and their reduced-motion posters
  from synthetic Ratatui buffers. Reviewed the stills and sample animation
  frames at README scale and checked that all 28 referenced assets decode.

## Objects tree glyphs - 30 November 2026

- The Nerd Font tier uses namespace braces for schemas and a numbered list
  for sequence groups and entries. Materialized views use layers and
  extensions use blocks. The shield and unlocked-lock mappings also match
  the bundled Nerd Fonts 3.5.1 index.
- Focused tests checked all six code points, single-cell widths and the tree
  labels in Nerd Font, Unicode and ASCII. A macOS arm64 PTY compared the live
  `public` schema and `orders_order_id_seq` on disposable PostgreSQL 18.7.
  The labels and columns matched, and the bundle's glyphs were rasterized
  at two sizes for visual inspection.
- Local `xtask verify` and `xtask security` passed. The database checks used
  plain TCP and verified TLS. The local Unix-socket fixture was unset.
- Merged as `f1651ae`. All 17 executed CI jobs and three CodeQL analyses
  passed on that commit. The scheduled fixture-drift job was skipped.
  [PR #216](https://github.com/tkomane/ignatius/pull/216)
  [CI](https://github.com/tkomane/ignatius/actions/runs/46500924348)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/46500924466)

## Portable SQL completion shortcut (`012`) - 30 November 2026

- `Ctrl+K`, then `Space`, opens completion in the SQL editor. The active prefix
  appears in the chord guide, help, footer and palette. Configured direct keys
  take precedence in hints. `Ctrl+Space` remains an alias when forwarded by
  the terminal. **Show schema completion** in the palette also works offline.
- A macOS arm64 PTY verified the new chord and the direct alias with automatic
  completion disabled, ordinary Space insertion, Escape preserving SQL and the
  caret, and terminal restoration on exit. Focused tests covered remaps, Tab
  navigation, and the offline palette. Native Warp input remains unverified.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- The SIGTERM test now waits for the chord guide in the reconstructed screen.
  Local `xtask verify` and `xtask security` passed, with PostgreSQL 18.7 over
  plain TCP and verified TLS. The local Unix-socket fixture was unset.
- Merged as `c159c53`. All 17 executed CI jobs and three CodeQL analyses
  passed on that commit. The scheduled fixture-drift job was skipped.
  [PR #215](https://github.com/tkomane/ignatius/pull/215)
  [CI](https://github.com/tkomane/ignatius/actions/runs/46493962521)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/46493962656)

## Guided psql editing and workbench QA (`076`) - 30 November 2026

- The command palette prepares supported psql commands for editing and removes
  standalone commands and trailing watch directives in one undoable edit.
  Opening saved SQL preserves an existing draft. Saved queries and snippets
  show the full filename before moving it to a recoverable `.removed` sibling.
  Snippet capture preserves editor bytes and reports the filesystem outcome.
- The preserved workbench changes cover narrow layouts, editor and completion
  rendering, result filtering and frozen columns, and retained watch diagnostics.
  A backend-ending error keeps completed statements and reports the interrupted
  statement's outcome as unknown. A retained-value refusal advises checking any
  write effects before retrying.
- On macOS arm64, real ASCII PTYs covered preparation, cancel, remove, undo,
  mouse selection, exact saved-file recovery, and terminal restoration. A
  snippet capture and removal journey also verified cancel, a hidden Enter
  during resize, and byte-for-byte recovery. The
  resource contract recorded p95 of 4.78 ms for input, palette, and completion
  over a synthetic catalogue, and 6.51 ms for grid interaction at the 1,000-row
  cap. Disposable PostgreSQL 18.7 covered termination during statement two and
  oversized write results. [Feature 076 tasks](../specs/076-guided-command-editing-and-workbench-qa/tasks.md)
- The local `xtask verify` and `xtask security` gates passed, including
  PostgreSQL 18.7 over plain TCP and verified TLS. The local Unix-socket
  test was skipped because its URI was unset.
- Merged as `b9970a7`. All 17 executed CI jobs and three CodeQL analyses
  passed on that commit, including the hosted Linux Unix-socket gate.
  The scheduled fixture-drift job was skipped.
  [PR #214](https://github.com/tkomane/ignatius/pull/214)
  [CI](https://github.com/tkomane/ignatius/actions/runs/46484316093)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/46484316107)

## First-Run Studio Preference Tuner & Offline Font Setup (`075`) - 30 November 2026

- **Feature `075` (`specs/075-first-run-studio-tuner-and-font-setup/`).**
  Adds the 4-step interactive Studio Preference Tuner (`src/app/setup.rs`,
  `src/ui/widgets/setup.rs`), bundled offline MIT-licensed
  `SymbolsNerdFontMono-Regular.ttf` (`assets/fonts/`, `src/platform/font.rs`)
  with atomic per-user installation across macOS, Linux, and Windows,
  `ignatius setup [--install-font]`, `--no-setup` / `IGNATIUS_NO_SETUP`,
  `Action::OpenSetup` (`tune-preferences`), Skip-writes-defaults + farewell
  re-entry card on first launch, and live theme/glyph/density/mouse/motion
  previews behind the modal.
- Review requires space for the destination and the complete staged patch.
  A pending write holds the preview, and the result card reports the actual
  disk outcome. `--no-setup` bypasses first-run setup without writing a file.
  Font installation preserves an occupied destination and leaves glyph
  selection to the user. [Feature 075 tasks](../specs/075-first-run-studio-tuner-and-font-setup/tasks.md)
- **Merged as `fe8f8b7`.** The exact PR head passed local formatting,
  `xtask verify` and the full security bundle. On macOS arm64, real PTYs
  covered first-run save success and failure, editor input, resize from
  100x30 to 30x6 and back, and clean restoration. Local PostgreSQL 18.7 ran
  over plain TCP and verified TLS. The Unix-socket boundary ran on hosted
  Linux. All 21 executed PR checks and all 20 executed checks on the merge
  commit passed. The scheduled fixture-drift job was skipped.
  [PR #213](https://github.com/tkomane/ignatius/pull/213)
  [CI](https://github.com/tkomane/ignatius/actions/runs/46476539882)
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/46476539813)

## Wave 124 - M28: Offline history search/stats/export, TUI preview, and M26-M28 docs sync - 28 November 2026

- **W16 / 074 PR #211 (`b168270`, branch `feat/m28-history-search-and-stats`) and PR 3B (branch `docs/m28-roadmap-and-readme-sync`).**
  PR #211 adds offline history query, latency/outcome aggregation, and export
  primitives in `src/history.rs` (`MAX_HISTORY_QUERY_LIMIT = 10_000`,
  `Outcome::parse`, `parse_since_timestamp`, `HistoryFilter`, `History::search`,
  `HistoryStats::compute`, `HistoryExportFormat`, `format_history_export` with
  defense-in-depth `mentions_a_credential` exclusion and `redact_text`), extends
  `HistoryAction` in `src/cli/mod.rs` with offline `ignatius history search`,
  `stats`, and `export` (with atomic `--output` publication, `--force` guard,
  and symlink/non-regular file refusal), and upgrades `Action::OpenHistory` to
  `Palette::from_history_entries` for `@db:`/`@env:`/`@status:` filters and
  sanitized multi-line Spotlight SQL previews while keeping `Palette::over_history`
  compatible. PR 3B reconciles `specs/072-*`, `073-*`, `074-*`,
  `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`,
  `docs/status.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`,
  and `tests/documentation_matches_the_build.rs`, keeping owner/human-gated
  tasks (`001` T051/T052, `007` T032/T033, `008` T033/T035) open.
  [Feature 074 tasks](../specs/074-history-search-export-and-m26-m28-docs-sync/tasks.md)
- **Verification scope for PR #211 (`b168270`) and PR 3B.** PR #211 passed
  local macOS arm64 `cargo --locked xtask verify` (2,059 `--lib` unit tests,
  all CLI/contract/integration suites against live plain `127.0.0.1:55432` and
  verified-TLS `localhost:55433` Docker PostgreSQL 18.7; Unix socket skipped
  locally) and hosted PR #211 CI + CodeQL (`21/21` executed checks green across
  PG 14-18, PG 18 Unix socket, Linux/macOS/Windows, MSRV 1.90.0, advisories,
  secret scan, and CodeQL; Reviewed PostgreSQL fixture drift skipped).
  `docs/m28-roadmap-and-readme-sync` passes local macOS arm64
  `cargo --locked xtask verify`, `cargo --locked xtask security`, and
  `diff -u AGENTS.md CLAUDE.md`.

## Wave 123 - M27: Structured result filtering and object quick SQL - 28 November 2026

- **W16 / 073 PR #209 (`d9da4a5`, branch `feat/m27-structured-result-filter`) and PR #210 (`1b00fe4`, branch `feat/m27-object-quick-sql`).**
  PR #209 adds `src/app/result_filter.rs` (`MAX_FILTER_TERMS = 16`,
  `MAX_FILTER_LEN = 1024`, unquoted/quoted column predicates `col:sub`,
  `col:=exact`, `col:!=exact`, `col:null` vs text `"null"`, `!negation`,
  numeric comparisons, unknown-column tracking rendered with `Theme`/`Token` in
  `src/ui/widgets/results.rs`, and `build_cell_filter_expression`) plus
  `filter-by-cell` (`Action::FilterBySelectedCell`) and `Action::Dismiss`
  clearing active Results filters. PR #210 adds pure quoted SQL builders in
  `src/query/object_sql.rs` (`DEFAULT_PREVIEW_LIMIT = 100`,
  `MAX_OBJECT_SQL_COLUMNS = 200`, `MAX_OBJECT_SQL_BYTES = 1 MiB`) and 4
  palette-only Object Tree actions (`object-select-preview`, `object-count-rows`,
  `object-insert-template`, `object-column-list`) inserting formatted SQL into
  the active editor in one undo step with zero DB side effects.
  [Feature 073 tasks](../specs/073-structured-result-filtering-and-object-quick-sql/tasks.md)
- **Verification scope for PR #209 (`d9da4a5`) and PR #210 (`1b00fe4`).**
  Both PRs passed local macOS arm64 `cargo --locked xtask verify` (2,045 and
  2,054 `--lib` tests respectively against live plain and TLS Docker PG 18.7;
  Unix socket skipped locally) and hosted PR CI + CodeQL (`21/21` executed
  checks green; Reviewed PostgreSQL fixture drift skipped).

## Wave 122 - M26: Session search_path and idle_in_transaction_session_timeout - 28 November 2026

- **W16 / 072 PR #207 (`6c3fdc0`, branch `feat/m26-idle-in-tx-timeout`) and PR #208 (`782a063`, branch `feat/m26-session-search-path`).**
  PR #207 adds `idle_in_transaction_session_timeout` across `ConnectionArgs`,
  `ConnectionTarget`, `SUPPORTED_KEYS`, `ConnectionConfig`, `Profile`,
  `PROFILE_FIELDS`, `--idle-in-transaction-session-timeout`, startup
  `SET idle_in_transaction_session_timeout = <ms>`, `SessionInfo`,
  `ConnectionPicker`, `doctor`, and compatibility docs. PR #208 adds
  `MAX_SEARCH_PATH_SCHEMAS = 32`, `parse_search_path`,
  `format_set_search_path_sql` (`quote_identifier`), startup & live
  `Session::set_search_path`, and `set-search-path` (`Action::SetSearchPath`,
  `NamePurpose::SetSearchPath`, generation-guarded async `Effect::SetSearchPath`).
  [Feature 072 tasks](../specs/072-session-search-path-and-idle-tx-timeout/tasks.md)
- **Verification scope for PR #207 (`6c3fdc0`) and PR #208 (`782a063`).**
  Both PRs passed local macOS arm64 `cargo --locked xtask verify` (2,034 and
  2,038 `--lib` tests against live plain and TLS Docker PG 18.7; Unix socket
  skipped locally) and hosted PR CI + CodeQL (`21/21` executed checks green;
  Reviewed PostgreSQL fixture drift skipped).

## Wave 121 - M25: Result-grid quick-stats, query-ready SQL/JSON copy, and docs sync - 28 November 2026

- **W16 / 071 PR #203 (`de0728e`, branch `feat/m25-grid-stats-sql-copy` @ `f2c6718`) and PR #204 (branch `docs/m25-roadmap-and-readme-sync`).**
  PR #203 adds live result-grid column quick-stats (`ColumnQuickStats` capped at
  `MAX_QUICK_STATS_DISTINCT = 10_000`, `NumericQuickStats` computed only when
  `non_null > 0` and every non-NULL cell parses as a finite `f64`,
  `ResultGridState::show_quick_stats` default `true`, `toggle-column-stats` in
  the Command Palette and `Ctrl+K g`, and a 1-line bottom summary bar using
  `Theme`/`Token` synced with `grid_capacity` and mouse hit-testing) plus pure
  query-ready copy builders in `src/query/copy_sql.rs` (`build_where_clause`,
  `build_in_list` capped at 200 distinct non-NULL values, and compact
  deterministic `build_row_json` with NUL refusal and 1 MiB bounds).
  `insert-where-clause` and `insert-in-list` insert SQL into the active editor
  as one undo step without executing SQL, while `copy-row-json` routes through
  the existing opt-in `[clipboard] osc52 = true` confirmation review
  (`pending_copy` / `CopyKind::RowJson` / `MAX_OSC52_BYTES`). PR #204
  reconciles Spec-Kit specs/tasks (`069`, `070`, `071` T005-T006),
  `docs/product/roadmap.md`, `docs/product/agent-delivery-plan.md`,
  `docs/status.md`, `docs/support/compatibility.md`, `CHANGELOG.md`, `README.md`,
  and `tests/documentation_matches_the_build.rs`, keeping owner/human-gated
  tasks (`001` T051/T052, `007` T032/T033, `008` T033/T035) open.
  [Feature 071 tasks](../specs/071-result-grid-quick-stats-sql-copy-and-docs/tasks.md)
- **Verification scope for PR #203 (`f2c6718`) and PR #204.** PR #203 passed
  local macOS arm64 `cargo --locked xtask verify` (2,034 `--lib` unit tests,
  all contract/integration suites against live plain `127.0.0.1:55432` and
  verified-TLS `localhost:55433` Docker PostgreSQL 18.7; Unix socket skipped
  locally because `IGNATIUS_TEST_PG_SOCKET_URI` is unset) and hosted PR #203
  CI + CodeQL (`21/21` executed checks across PostgreSQL 14-18, PG 18 Unix
  socket, Linux/macOS/Windows, MSRV 1.90.0, dependency advisories, secret scan,
  and CodeQL; Reviewed PostgreSQL fixtures skipped). `main` CI/CodeQL on
  `de0728e` was in progress when PR #204 branched; PR #204 passes local
  macOS arm64 `cargo --locked xtask verify` and `cargo --locked xtask security`
  against live plain and verified-TLS Docker PostgreSQL 18.7 (with Unix socket
  skipped locally because `IGNATIUS_TEST_PG_SOCKET_URI` is unset, `gitleaks`
  skipped in a linked git worktree, and `cargo-deny` skipped when absent from
  `PATH`).

## Wave 120 - M24: SQL editor power tools - 27 November 2026

- **W16 / 070 PR #201 (`d00c2a7`, branch `feat/m24-editor-edit-ops` @ `b7b4fb8`) and PR #202 (`f51f727`, branch `feat/m24-editor-find-replace` @ `5d2efc5`).**
  PR #201 delivered purely in-memory, UTF-8-safe SQL editor line operations
  (`toggle_line_comment` on `Ctrl+/` / `toggle-comment`, `duplicate_line` on
  `Ctrl+Shift+D` / `duplicate-line`, `move_line_up` on `Alt+Up` / `move-line-up`,
  `move_line_down` on `Alt+Down` / `move-line-down`, and non-mutating
  `jump_to_line` on `Ctrl+L` / `jump-to-line` via `NamePurpose::JumpToLine`)
  with single-undo isolation, `BufferManager` sync, and zero disk or database
  I/O. PR #202 delivered bounded literal Find & Replace (`MAX_FIND_MATCHES = 10_000`,
  `find_matches`, `replace_match`, atomic 1-undo `replace_all`,
  `FindReplaceState`, `Ctrl+F` / `find-in-buffer`, `Ctrl+H` /
  `replace-in-buffer`, `F3` / `find-next`, `Shift+F3` / `find-prev`,
  `Alt+C`/`Alt+R`/`Alt+A`, buffer-switch clearing, and `Theme`/`Token` bar and
  match highlighting).
  [Feature 070 tasks](../specs/070-sql-editor-power-tools/tasks.md)
- **Verification scope for PR #201 (`b7b4fb8`) and PR #202 (`5d2efc5`).** Both
  PRs passed local macOS arm64 `cargo --locked xtask verify` (2,011 / 2,018
  `--lib` unit tests, all contract/integration suites against live plain
  `127.0.0.1:55432` and verified-TLS `localhost:55433` Docker PostgreSQL 18.7;
  Unix socket skipped locally because `IGNATIUS_TEST_PG_SOCKET_URI` is unset).
  Hosted PR #201 and PR #202 checks passed `21/21` executed checks each, and
  `main` CI and CodeQL passed on both `d00c2a7` and `f51f727` across PostgreSQL
  14-18, PG 18 Unix socket, Linux/macOS/Windows, MSRV 1.90.0, and CodeQL
  (Reviewed PostgreSQL fixtures skipped).

## Wave 119 - M23: Multi-host failover and session timeouts - 27 November 2026

- **W16 / 069 PR #199 (`6b159f3`, branch `feat/m23-multi-host-failover` @ `366af4b`) and PR #200 (`dc849e0`, branch `feat/m23-session-timeouts` @ `53e3b4c`).**
  PR #199 implemented libpq-compatible comma-separated `host`/`port` resolution
  (`MAX_ENDPOINTS = 16`, `Endpoint`, `candidate_targets()`, `for_endpoint()`,
  bracketed IPv6, conservative `VerifyFull` default whenever any candidate host
  is non-local, per-endpoint `.pgpass` lookup when no explicit password was
  supplied, sequential failover alongside `target_session_attrs` without TLS
  downgrade or post-success retry, redacted multi-endpoint failure summaries,
  `SessionInfo::target` connected-endpoint reporting, and object-tree pinning).
  PR #200 added configurable `statement_timeout` and `lock_timeout`
  (`parse_timeout_duration` supporting `0`/`0ms`/`0s`, integer seconds, or
  `ms`/`s`/`m`/`h` up to 24h; `--statement-timeout` / `--lock-timeout`,
  URI/kv/service, profile `statement-timeout` / `lock-timeout`, `[connection]`
  `statement-timeout-seconds` / `lock-timeout-seconds`, integer-millisecond
  `SET` startup enforcement, bounded `30s`/`5s` object-tree metadata timeouts,
  and `ConnectionPicker` / `Connection details` / `doctor` surfacing).
  [Feature 069 tasks](../specs/069-multi-host-failover-and-session-timeouts/tasks.md)
- **Verification scope for PR #199 (`366af4b`) and PR #200 (`53e3b4c`).** Both
  PRs passed local macOS arm64 `cargo --locked xtask verify` (1,994 / 2,002
  `--lib` unit tests, 97 / 99 `postgres_integration` tests against live plain
  `127.0.0.1:55432` and verified-TLS `localhost:55433` Docker PostgreSQL 18.7;
  Unix socket skipped locally because `IGNATIUS_TEST_PG_SOCKET_URI` is unset)
  and `cargo --locked xtask security` (`gitleaks` skipped in linked worktree and
  `cargo-deny` skipped when absent from `PATH`). Hosted PR #199 and PR #200
  checks passed `21/21` executed checks each, and `main` CI and CodeQL passed
  on both `6b159f3` and `dc849e0` across PostgreSQL 14-18, PG 18 Unix socket,
  Linux/macOS/Windows, MSRV 1.90.0, and CodeQL (Reviewed PostgreSQL fixtures
  skipped).

## Wave 118 - M22: Saved query collections, offline CLI, and documentation alignment - 27 November 2026

- **W16 / 068 PR #197 (`3111f0e`, branch `feat/m22-query-collections` @ `3cd2cb9`) and PR #198 (branch `docs/m22-roadmap-and-readme-sync`).**
  Added single-level saved query collections (`collection/name` under `queries_dir`)
  with strict lexical/segment checks (max one `/`, no `\`, `.`, `..`, `:`,
  control characters, or Windows-reserved device names), `symlink_metadata`
  non-symlink directory and regular-file validation, 1 MiB read caps,
  `-- @tag:` / `-- @tags:` / `-- @description:` SQL header parsing, Saved
  Queries palette search and bounded multi-line SQL preview, and offline
  `ignatius queries list [--collection <NAME>] [--tag <TAG>] [--format text|json]`
  and `ignatius queries show <NAME>` in PR #197. PR #198 reconciles Spec-Kit
  tasks (`066` T007-T010, `067`, `068`), `docs/product/roadmap.md`,
  `docs/product/agent-delivery-plan.md`, `docs/status.md`,
  `docs/support/compatibility.md`, `CHANGELOG.md`, and `README.md`, keeping
  owner/human-gated tasks (`001` T051/T052, `007` T032/T033, `008` T033/T035)
  open. [Feature 068 tasks](../specs/068-saved-query-collections-and-roadmap-alignment/tasks.md)
- **Verification scope for PR #197 (`3cd2cb9`).** Passed local macOS arm64
  `cargo --locked xtask verify` (1,986 `--lib` unit tests, all CLI/doc/resource-bound
  contracts, and plain + verified TLS Docker PostgreSQL 18.7 integration; Unix
  socket skipped locally because `IGNATIUS_TEST_PG_SOCKET_URI` is unset) and
  `cargo --locked xtask security` (`gitleaks` and `cargo-deny` skipped locally).
  Hosted PR #197 checks passed 21/21 executed checks (PostgreSQL 14-18, PG 18
  Unix socket, Linux/macOS/Windows, MSRV, dependency advisories, secret scan,
  and CodeQL; Reviewed PostgreSQL fixtures skipped). `main` CI/CodeQL on
  `3111f0e` was in progress when PR #198 branched; PR #198 passes local
  `cargo --locked xtask verify` and `cargo --locked xtask security` on macOS
  arm64 against live plain and verified TLS Docker PostgreSQL 18.7 (with Unix
  socket, `gitleaks`, and `cargo-deny` skipped locally).

## Wave 117 - M21: Adaptive multi-column chords, tab pinning, and result snapshot diffing - 26 November 2026

- **W16 / 067 PR #195 (`e28dfbb`, `feat/m21-result-snapshot-diff`) and PR #196 (`7c4cd15`, `feat/m21-chords-and-buffer-tabs`).**
  Implemented strictly in-memory `PinnedResult` snapshots (`pin-result`,
  bounded at 10,000 rows, 512 columns, 64 KiB/cell, cleared on target/profile
  switch or quit), the scrollable `ResultDiff` A/B overlay (`compare-result`)
  with `SchemaDelta`, `Keyed` vs explicit `Positional` alignment, and
  `[+]`/`[-]`/`[~]`/`[=]` badges, plus offline `ignatius result-diff` over
  bounded local JSON/NDJSON files (16 MiB cap, symlink/non-regular refusal,
  atomic `--output`) in PR #195. PR #196 upgraded `render_chords` to 1, 2, or 3
  balanced columns so all 58 `Ctrl+K` chords remain visible on `120x30+`
  terminals in Unicode and ASCII, and added session buffer pinning
  (`Ctrl+K 9` / `pin-buffer`, refusing accidental closes until unpinned) and
  single-line session tab renaming (`Ctrl+K 0` / `rename-buffer`).
  [Feature 067 tasks](../specs/067-multi-column-chords-tabs-and-result-diff/tasks.md)
- **Verification scope.** Both PRs passed local macOS arm64
  `cargo --locked xtask verify` against plain and verified TLS Docker
  PostgreSQL 18.7 (1,970 / 1,976 `--lib` unit tests, all contract suites; Unix
  socket skipped locally) and `cargo --locked xtask security` (`gitleaks` and
  `cargo-deny` skipped locally). Hosted PR and `main` CI and CodeQL passed on
  both `e28dfbb` and `7c4cd15` across PostgreSQL 14-18, PostgreSQL 18 Unix
  socket, Linux, macOS, Windows, and MSRV.

## Wave 116 - M20: Optimistic cell concurrency guard and target_session_attrs routing - 26 November 2026

- **W16 / 066 PR #193 (`7d68ed5`, `feat/m20-target-session-attrs`) and PR #194 (`759f4f9`, `feat/m20-optimistic-cell-update`).**
  Implemented libpq-compatible `target_session_attrs` (`any`, `read-write`,
  `read-only`, `primary`, `standby`) across CLI (`--target-session-attrs`),
  URI/keyword strings, `pg_service.conf`, `PGTARGETSESSIONATTRS`, TOML profiles
  (`target-session-attrs`), `doctor`, and `Session::bootstrap()` using
  `transaction_read_only` and `pg_is_in_recovery()` with `DiagnosticKind::Connection`
  refusal and zero silent downgrade or retry (#193). Guarded ordinary
  cell-to-`UPDATE` edits (`Ctrl+K u`) in `src/query/update.rs` with `IS NULL`
  or bytewise `pg_catalog.format('%s', ...)` `C`-collation checks using
  secret-bound `:__ignatius_old_value`, review disclosure in `src/ui/review.rs`,
  and truthful `Some(0)` conflict notices in `src/app/update.rs` without retry
  (#194).
  [Feature 066 tasks](../specs/066-optimistic-cell-concurrency-and-session-routing/tasks.md)
- **Verification scope.** Both PRs passed local macOS arm64
  `cargo --locked xtask verify` against plain and verified TLS Docker
  PostgreSQL 18.7 (1,950 / 1,956 `--lib` unit tests, 91+ `postgres_integration`
  tests, all contract suites; Unix socket skipped locally). Hosted PR checks
  passed 21/21 executed checks on both #193 and #194 (PostgreSQL 14-18, PG 18
  Unix socket, Linux/macOS/Windows, MSRV, and CodeQL), and `main` CI and
  CodeQL passed at `759f4f9` (the superseded `7d68ed5` main run was cancelled
  when #194 merged immediately after it).

## Wave 115 - Confirm bulk COPY import completion - 26 November 2026

- **W05 / 028 T008.** Bulk import requires the COPY row count and
  ReadyForQuery on the original request. Deferred server rejections
  retain SQLSTATE. Caller-managed transactions, Ignatius-owned commit
  and dry-run rollback each retain their existing ownership and outcome
  checks. [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused verification.** The new regression failed on the baseline,
  which reported two imported rows after the server rejected them. The
  fix passed the three import tests on plain and verified TLS PostgreSQL
  18.7. They cover deferred rejection, same-session recovery, a caller
  rollback after a successful unwrapped COPY, and owned transaction
  checks.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** The
  baseline CLI exited 0 after a deferred unique constraint rejected the
  unwrapped import. The fix returns exit 7 and SQLSTATE 23505 with empty
  stdout for both unwrapped and wrapped imports. Independent SQL confirmed
  the original durable row on both transports. A successful dry run left
  that state intact, and a later unwrapped call committed one verified row.

## Wave 114 - Stream bulk COPY exports to named files - 26 November 2026

- **W05 and W10 / 028 T007.** Named exports feed COPY chunks to the
  existing private partial writer. PostgreSQL must confirm completion
  before the final file is published. An early failure leaves both paths
  free, a late server failure identifies the retained partial, and a
  confirmed zero-byte result publishes an empty file. Stdout still
  buffers through confirmation. [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused verification.** Two executable contracts passed on macOS
  arm64 with live PostgreSQL 18.7. They covered a deferred server error,
  SQLSTATE and path disclosure without payload text, a missing column
  before any payload, and confirmed zero-byte replacement. A separate
  verified TLS run preserved the existing file, left exact incomplete
  bytes with Unix mode 0600, kept stdout empty after the error, and then
  matched successful CSV on both routes.
- **Progress and memory evidence.** With the old final present, an
  advisory lock paused COPY after the first rows. The baseline had no
  partial. The streaming binary wrote more than 4.6 MB before the server
  completed. Releasing the lock published 4,920,005 bytes with the same
  SHA-256 on both builds. Each of three alternating macOS arm64 debug
  runs at 8.2 MB and 82 MB produced the expected count and digest for
  41-byte CSV rows on plain PostgreSQL 18.7. The median peak resident
  memory moved from 28.7 to 99.1 MiB on the baseline and stayed near
  19.8 MiB with streaming. Median elapsed time for 82 MB was 2.13 seconds
  on the baseline and 2.43 seconds with streaming.

## Wave 113 - Confirm bulk COPY before publishing exports - 26 November 2026

- **W05 / 028 T006.** Bulk export waits for the COPY command tag and
  ReadyForQuery on its original request. Startup, payload and completion
  errors preserve SQLSTATE and omit server-controlled diagnostic text.
  At this wave both routes still buffered the COPY payload.
  [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused verification.** Five live cases passed, covering a private
  missing-column diagnostic, deferred rejection and same-session reuse,
  exact nonempty and header-only CSV, transactional COPY and binary sync.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** The
  baseline returned success and published bytes after a deferred unique
  constraint rejected the autocommit request. The fix returned exit 7 and
  SQLSTATE 23505 over plain and verified TLS, with empty stdout and the
  original forced destination intact. Independent SQL still saw one row.
  Successful COPY stdout and file exports matched exact CSV bytes.

## Wave 112 - Preserve export destinations and recovery files - 26 November 2026

- **W10 / 021 T026.** Query, COPY file and retained-row exports reserve
  their partial exclusively. Default publication uses an atomic no-replace
  move. `--force` can replace the final name after the new file is complete.
  File write failures identify the retained partial. Query connection failures
  leave the output path free. [Feature 021 tasks](../specs/021-intentional-exports/tasks.md)
- **Focused verification.** Three regressions failed on the baseline. The
  fix passed 22 writer, filesystem and notice checks and five CLI contracts,
  including interrupted streaming and live COPY output.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** An
  independent final file appeared while a query was running. The fix exited
  9 and preserved exact final and partial bytes. A stale partial blocked
  `--force`. Moving it allowed the explicit replacement. COPY stdout and
  file output matched byte for byte. An owned ASCII workbench displayed the
  occupied path and recovery instructions, then wrote the retained row to a
  fresh destination and quit normally.

## Wave 111 - Restore both editor panes after a crash - 26 November 2026

- **W10 / 043 T014.** Version 1 journals optionally record the secondary
  tab's original position. Recovery remaps both panes through filtered
  tabs and uses the next retained tab when the secondary position is
  unavailable. The prior journal survives until an atomic checkpoint
  replaces it. [Feature 043 tasks](../specs/043-session-state-and-crash-recovery/tasks.md)
- **Focused verification.** Both saved-pane regressions and the early
  journal removal failed on the baseline. The fix passed 28 recovery and
  reducer tests and nine recovery executable contracts.
- **Owned offline macOS arm64 PTYs.** The baseline reopened C/A after
  checkpointing C/B. The fix reopened C/B through two successive crashes
  in each orientation, retained the dirty draft and left all three saved
  files intact. An exact 24 MiB legacy journal survived a checkpoint size
  refusal byte for byte. Closing one synthetic tab let the next checkpoint
  save both pane positions. The journeys ended with a clean quit.

## Wave 110 - Keep the object-tree backend identifiable - 26 November 2026

- **W05 / 007-object-definitions T002.** Object-tree connections retain
  the `(objects)` marker in PostgreSQL. Names that fit keep their custom
  prefix. Long or non-printable names use the default prefix on the object
  connection. The query connection keeps its configured name.
  [Object definitions tasks](../specs/007-object-definitions/tasks.md)
- **Focused verification on macOS arm64 and PostgreSQL 18.7.** The two
  PIDs reported the same 63-character name on the baseline. The fix
  preserved the query name and showed the marked object name in
  `pg_stat_activity`. The dedicated backend read the catalogue and
  PostgreSQL refused a write with SQLSTATE 25006.

## Wave 109 - Show the shared object-tree connection with history off - 26 November 2026

- **W05 / 007-object-definitions SEC-704 and SC-706.** The history and
  shared object-tree notices now occupy independent header parts. Both
  are visible when the available width fits them.
  [Object definitions tasks](../specs/007-object-definitions/tasks.md)
- **Focused verification.** All 134 layout tests passed. The new render
  regression checks history disabled, paused and temporarily suppressed
  alongside the fallback, including ASCII without colour.
- **Executable verification on a macOS arm64 PTY and PostgreSQL 18.7.**
  The baseline refreshed the tree on one backend but hid the fallback
  while history was off. A login limited to one connection showed both
  notices on the fixed 180-by-40 ASCII header. A schema created after the
  refusal appeared after reload, and the original backend answered a
  follow-up query with its read-only setting off. Quitting restored the
  cursor, bracketed paste mode and alternate screen.

## Wave 108 - Verify restricted completion over plain and TLS - 26 November 2026

- **W05 / 012 T035.** Two independent transport cases compare real SELECT
  permissions with the same session's completion snapshot and candidates.
  The granted table is readable. The denied table returns SQLSTATE 42501
  and is marked `not readable by this role` in schema completion.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- **Focused verification on macOS arm64 and PostgreSQL 18.7.** Both
  cases ran against the disposable fixtures. One established a plain
  connection and the other asserted active `verify-full` transport.
  Three related restricted-role checks also passed.

## Wave 107 - Resolve completion qualifiers by SQL scope - 26 November 2026

- **W02 / 012 T034.** An in-scope relation alias takes precedence over a
  same-named schema in an expression. Schema completions remain
  available in relation-name slots, and aliases with unavailable
  column metadata have an empty column list.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- **Focused verification.** Two new regressions failed on the baseline.
  All 32 completion and plain-mode unit tests passed on the fix.
  Cases covered quoted and bare identifiers, closed subqueries, and
  qualified relation slots in JOIN and FROM lists.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** With a
  real schema and alias sharing a name, `\complete` offered the scoped
  columns. Accepting the column produced the expected result row.
  A separate JOIN completion still offered the schema table.

## Wave 106 - Preserve transaction ownership for direct seed inserts - 26 November 2026

- **W03 / 040 T013.** Nonempty direct seeding requires an idle session
  and owns one transaction for all generated INSERT batches. Active and
  failed caller transactions remain under caller control. The CLI reports
  PostgreSQL's affected-row count after commit.
  [Feature 040 tasks](../specs/040-synthetic-test-fixture-generator/tasks.md)
- **Focused verification.** Four live regressions failed on the baseline
  and passed on the fix. Five related sync and import checks and seven
  seed unit tests also passed.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** A trigger
  skipped one of 101 generated rows. Independent SQL found 100 inserts,
  matching the fixed CLI's count. The quoted standalone SQL script matched
  the baseline byte for byte. Existing rows and output survived a later
  INSERT refusal, and a deferred constraint rejected the commit without
  adding rows. A lost commit acknowledgment was source-reviewed.

## Wave 105 - Confirm production-classified seed inserts - 26 November 2026

- **W04 / 040 T012.** Direct seed insertion requires
  `--confirm-production` for a production-classified target. The CLI
  refuses an unconfirmed insert before authentication or connection
  and leaves the report path untouched. Fixture rendering is available
  without insertion. [Feature 040 tasks](../specs/040-synthetic-test-fixture-generator/tasks.md)
- **Focused verification.** Four CLI subprocess checks passed for
  provider and connection preflight, help, and output protection.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** A
  production-labelled profile and a classified literal target both
  refused an unconfirmed insert. An independent query verified the prior
  row after the refusals and fixture rendering. A confirmed insert
  committed the same two deterministic rows as the rendered fixture.

## Wave 104 - Keep temporary tables out of sync and seed discovery - 26 November 2026

- **W03 / 039 T014 and 040 T011.** The shared dependency graph and seed
  column discovery include permanent and unlogged user tables.
  Temporary tables and their foreign keys no longer enter discovered
  plans. [Sync tasks](../specs/039-cross-database-copy-and-sync-pipelines/tasks.md)
  [Seed tasks](../specs/040-synthetic-test-fixture-generator/tasks.md)
- **Focused macOS arm64 verification with PostgreSQL 18.7.** A separate
  session held a temporary parent and child open. The graph and seed
  discovery omitted both tables and their actual temporary namespace, and
  kept the permanent parent ahead of the dependent unlogged child. The
  live regression and fourteen sync and seed unit tests passed.
- **Executable verification.** Baseline default sync dry-run failed on the
  other session's temporary table, which also appeared in seed output.
  The fix counted three rows across the permanent and unlogged tables
  in dependency order, and generated one fixture row for each in the
  same order. Independent PostgreSQL reads verified the original rows.

## Wave 103 - Confirm writes to production-classified sync destinations - 26 November 2026

- **W04 / 039 T013.** Sync append and truncate require
  `--confirm-production` for a production-classified destination. The
  refusal occurs before either connection authenticates or connects.
  Target profiles keep their configured environment. Literal targets can use
  `--target-environment`, and source classification stays independent.
  [Feature 039 tasks](../specs/039-cross-database-copy-and-sync-pipelines/tasks.md)
- **Focused verification.** Eight CLI subprocess checks passed. They
  exercised provider and connection preflight, an explicitly classified
  literal destination, profile classification and output protection.
- **Executable verification on macOS arm64 and PostgreSQL 18.7.** The
  production-labelled synthetic destination kept its original rows after
  unconfirmed profile and literal attempts and a dry run. An explicit
  confirmation committed the two expected replacement rows, as observed
  independently in PostgreSQL.

## Wave 102 - Commit binary sync destination writes together - 26 November 2026

- **W03 / 039 T012.** One destination transaction owns grouped truncation
  and every selected binary COPY. An active or failed caller transaction
  keeps its owner. The sync refuses a same-database write through an
  alternate connection address and reports success after acknowledged
  commit. [Feature 039 tasks](../specs/039-cross-database-copy-and-sync-pipelines/tasks.md)
- **Focused macOS arm64 verification with PostgreSQL 18.7.** Four live
  sync tests and seven sync unit tests passed. The live cases covered
  the direct helper, refusal in active and failed transactions, and
  durable parent and child rows after a later COPY failure.
- **Executable verification.** The baseline left a prior child truncation
  committed after PostgreSQL refused a later truncate. The fix verified
  grouped replacement, omitted-dependent refusal, explicit CASCADE,
  targetless dry run, empty plans, and same-database aliases. Independent
  reads found the old rows after both a later CHECK rejection and a
  deferred UNIQUE rejection at commit. Lost commit acknowledgment was
  handled in code and was outside this fixture check.

## Wave 101 - Stream completion catalogue rows - 26 November 2026

- **W10 / 012 T033.** Relation, function and column queries map decoded
  rows as they arrive. Completion and the ER preview receive the full
  ordered snapshot after all three queries complete.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- **Matched release builds on macOS arm64 and PostgreSQL 18.7.** Three
  fresh processes per build each loaded the same control and scaled
  fixtures. Median peak resident memory fell from 20.7 MiB (19.4-20.8)
  to 11.1 MiB (11.1-11.3). Independent SQL counts and ordered snapshot
  fingerprints matched across builds, including all 2,100 relations,
  24,600 columns and 200 functions in the scaled fixture.
- **Acquisition time.** Each process measured seven loads after a warmup.
  The scaled median of process medians was 80.1 ms before and 73.7 ms after.
  The control medians were 10.6 ms and 10.8 ms. The timing ranges overlapped.
  The retained snapshot and driver buffers still scale with the workload.
- **Focused verification.** The live PostgreSQL catalogue metadata snapshot,
  ten completion tests and four resource-bound contracts passed.

## Wave 100 - Protect copied values in binary sync diagnostics - 26 November 2026

- **W04 / 039 T011.** Binary COPY, source dry-run counts and destination
  truncation use fixed failure phases and retain validated SQLSTATE when
  available. Connection loss advises checking the destination before
  continuing. [Feature 039 tasks](../specs/039-cross-database-copy-and-sync-pipelines/tasks.md)
- **Focused macOS arm64 verification with PostgreSQL 18.7.** The regression
  detected disclosure on a synthetic destination uniqueness refusal on the
  baseline. The fix preserved SQLSTATE 23505 while omitting the copied value
  from plain, JSON and debug diagnostic representations. The existing import
  commit-failure privacy test also passed.
- **Executable verification.** The CLI preserved query exit 7 and retained
  SQLSTATE 23505 for a duplicate row and 42P01 for a missing truncate target.
  Verbose stderr and trace logging omitted the copied value. A successful
  transfer recorded one row and the exact binary byte count, and an
  independent PostgreSQL session saw the expected destination row.

## Wave 99 - Index completion catalogue column assembly - 26 November 2026

- **W10 / 012 T032.** Catalogue assembly looks up each exact schema and
  relation pair once per column through an index. The same queries, metadata,
  privileges, relation order and column order feed completion and the ER
  preview.
  [Feature 012 tasks](../specs/012-schema-completion/tasks.md)
- **Matched release-build measurements on macOS arm64 and PostgreSQL 18.7.**
  Seven timed loads per case followed one warmup. On the 2,100-relation,
  24,600-column and 200-function fixture, median fetch-and-assembly fell
  from 161.0 ms (159.4-171.5 ms) to 70.4 ms (61.4-76.8 ms). On the
  40-relation, 360-column and 20-function control, the medians were 7.3
  and 7.0 ms. Both builds retained all expected rows per schema and the
  final test relation with its ordered columns.
- **Focused verification.** Ten completion tests, the live catalogue
  metadata snapshot, and all four existing resource-bound contracts passed.
  The timing samples cover PostgreSQL fetch plus assembly.

## Wave 98 - Verify explicit rollback after Unix-socket cancellation - 26 November 2026

- **W05 / 001 T061.** The existing hosted Linux socket job now has a second
  cancellation case inside a caller-owned transaction. It observes the exact
  running statement from an independent socket session before cancelling.
  It requires SQLSTATE 57014 and a failed transaction, then 25P02 on a
  subsequent query. An explicit ROLLBACK must restore useful autocommit on
  the original backend, with PostgreSQL's client address still NULL.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)
- **Local scope.** All three socket cases compiled on macOS arm64 and reported
  skips because the socket URI was unset. Live acceptance uses the pinned
  PostgreSQL 18 socket job on hosted Linux. T052 still tracks Linux desktop
  hand use.

## Wave 97 - Preserve PostgreSQL dollar-quote boundaries - 26 November 2026

- **W03 / 022 T031.** Statement splitting, named-parameter discovery,
  formatting and syntax highlighting now share PostgreSQL's dollar
  delimiter rules. The scanner keeps dollar signs inside unquoted
  identifiers and preserves literal bytes, exact tag case and UTF-8
  offsets.
  [Feature 022 tasks](../specs/022-parameters-prompted/tasks.md)
- **Focused verification.** Six regressions failed on the baseline.
  The fix passed 170 query, eleven metacommand and eighteen plain-mode
  checks. Cases include externally bound parameters, positional
  parameters, unmatched tags and formatter output.
- **Read-only executable comparison on macOS arm64 and PostgreSQL 18.7.**
  The baseline treated a literal's colon as a named parameter and lost a
  result after a dollar-bearing alias. The corrected CLI matched both
  PostgreSQL result sets, including the exact literal and aliased column.

## Wave 96 - Report import source file failures before COPY - 26 November 2026

- **W03 / 028 T005.** The wizard reports unreadable or invalid source input,
  clears cached preview and result data and requires a completed preview
  before it can run. A read failure after preview returns to the source
  step before COPY begins.
  [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused verification.** Three regressions failed on the baseline.
  Eight import checks passed on the fix. A disposable PostgreSQL statement
  trigger counted zero COPY statements for a removed source and one for
  a readable header-only source with zero affected rows.
- **Owned macOS arm64 PTY with PostgreSQL 18.7.** Initial absence, invalid
  UTF-8 after a valid preview and removal before execution preserved the
  query backend's last statement and start time. An independent session
  saw zero durable rows for all three failures. The wizard recovered
  through a fresh preview and reported the verified zero-row and one-row
  import results.

## Wave 95 - Require typed approval for production imports - 26 November 2026

- **W03 / 028 T004.** The wizard shows the resolved database, destination
  and commit or rollback intent before requiring the exact database name.
  One acceptance authorizes one configuration on the reviewed query
  session. Queued work rechecks that session under the SQL gate before
  starting COPY.
  [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused verification.** Two confirmation regressions failed on the
  baseline reducer. The fix passed five import checks, including duplicate
  submission, rejected and retired approvals, and a disposable PostgreSQL
  test of retirement while queued and after BEGIN. The latter confirmed
  autocommit recovery and zero imported rows.
- **Owned macOS arm64 PTY with PostgreSQL 18.7.** A disposable target labelled
  Production required the exact database name. Blank, wrong-case and
  dismissed entries left the table empty. An approved dry run also left it
  empty. A new exact approval committed one CSV row, which an independent
  session read back.

## Wave 94 - Refuse reviewed cell edits in a read-only transaction - 26 November 2026

- **W03 / 023 T023.** Replace Cell checks the query backend's effective
  transaction read-only setting under the user SQL gate before asking for
  a replacement value. A refusal preserves the retained row and the
  caller's transaction. The catalog continues to report role privileges.
  [Feature 023 tasks](../specs/023-cell-update/tasks.md)
- **Focused verification.** The baseline opened a prompt after
  `BEGIN READ ONLY`. Twelve cell-edit checks and the qualified
  `pg_temp` integration case passed on the fix. The live regression
  also covered a default read-only session and an explicit read-write override.
- **Owned macOS arm64 PTY with PostgreSQL 18.7.** The fixed workbench refused
  the action before replacement input, kept `TX ACTIVE`, and executed a
  control query in the same transaction. After explicit rollback, Replace
  Cell opened again. An independent session confirmed the row was unchanged.

## Wave 93 - Restore the Unix terminal on SIGTERM during a key chord - 26 November 2026

- **W07 / 001 T060.** The registered Unix SIGTERM reaches the existing quit
  path even while a keyboard chord or modal owns input. Terminal cleanup,
  notice retirement and editor recovery use the ordinary shutdown path.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)
- **Owned macOS arm64 PTY.** The baseline stayed alive and left the PTY raw
  after one SIGTERM during Ctrl+K. With the fix, one signal produced a normal
  exit, restored cursor, mouse, paste and screen state in order, and restored
  canonical input, echo and signal flags. A reader on the same PTY received a
  cooked line without reset. The PTY case passed in 0.89 seconds.
- **Focused tests.** The reducer preserved the draft while its termination
  path began notice retirement. The startup watcher still delivered a
  signal received before the runtime first polled it. Native Windows and
  Linux hand-use acceptance remain under T051 and T052.

## Wave 92 - Keep bulk import transactions under caller control - 26 November 2026

- **W03 / 028.** CLI rejects dry-run with `--no-transaction` before reading the
  file or connecting. The wizard uses the query backend for COPY. Wrapped
  imports require autocommit, and dry-run reports success after PostgreSQL
  acknowledges rollback. COPY and commit diagnostics omit server text
  that can contain row values and retain SQLSTATE when available.
  [Feature 028 tasks](../specs/028-data-import-export-and-backup/tasks.md)
- **Focused macOS arm64 verification with PostgreSQL 18.7.** The baseline
  failed the argument-conflict and session-ownership regressions. The fix
  passed the CLI regression and three live import tests covering COPY
  failure, dry-run row counts, a caller-owned transaction, explicit
  unwrapped mode and a deferred unique constraint at commit.
- **Executable witnesses.** The baseline CLI claimed rollback while an
  observer saw one imported row. The fixed CLI refused the conflicting
  flags, left zero rows after a valid dry run and committed one row when
  explicitly run unwrapped. In a real macOS PTY, the fixed wizard refused
  a wrapped import and preserved the query backend, transaction identity
  and uncommitted row. After the user rolled back, the same wizard imported
  one CSV row. A separate PostgreSQL session verified the durable row counts.

## Wave 91 - Verify cancellation over a PostgreSQL Unix socket - 26 November 2026

- **W05 / 001 T059.** The existing Linux socket job now verifies ordinary
  cancellation as well as query execution. Both sessions prove Unix-socket
  transport on PostgreSQL. An independent backend observes the exact tagged
  running statement before cancellation. The original backend returns
  SQLSTATE `57014` and succeeds on a later autocommit query within the
  test's 20-second deadline.
  [Foundation tasks](../specs/001-foundation-vertical-slice/tasks.md)
- **Hosted rehearsal.** The exact `447343e` candidate passed both socket
  tests in 0.18 seconds on hosted Ubuntu 26.04 with the reviewed PostgreSQL
  18.7 fixture. The image index digest was
  `sha256:0115267ab5a509022df9319c77be365cef335adb71556c75f60f5360ee247e71`.
  [Linux socket job](https://github.com/tkomane/ignatius/actions/runs/45729927329/job/139609115539)
- **Local scope.** The socket test binary compiled on macOS arm64. Both
  socket tests reported skips because the local fixture URI was unset.
  The tagged-query observer predicate matched the owned TCP fixture.
  Linux desktop hand-use acceptance remains open under T052.

## Wave 90 - Clear completed error markers on tab changes - 26 November 2026

- **W02 / 013 T028.** An actual editor tab change or restored workspace
  clears a mapped error marker and excerpt. The server diagnostic remains
  visible with a source note. A no-op tab action preserves the existing
  marker, and a fresh query can map a new location.
  [Feature 013 tasks](../specs/013-errors-at-cursor/tasks.md)
- **Focused verification.** Five regression cases failed on the baseline.
  The corrected build passed 16 marker checks and seven position-mapper
  checks. The cases include equal-revision tabs, new and closed tabs,
  snippet tabs, recovery identity reuse and no-op controls.
- **Owned macOS arm64 PTYs with PostgreSQL 18.7.** A real server failure
  first pointed to statement 2, line 2, column 8 in the original draft.
  The baseline showed that marker and excerpt on the unrelated next tab.
  The corrected workbench kept the original server diagnostic and the
  second tab's caret at column 3, cleared the stale marker and excerpt,
  and recorded one failed history entry for the submitted SQL. Both
  files retained their bytes and both workbench processes exited zero.

## Wave 89 - Keep watch positions with the watched query - 26 November 2026

- **W02 / 050 T010.** Bare watch and periodic runs keep a server position
  with their watched SQL. The first literal companion query still maps into
  its original editor buffer, including the server statement ordinal.
  The editor identity covers the buffer ID and revision. Crash recovery
  retires a prior editor source, and scheduled runs wait through a
  parameter prompt or run confirmation.
  [Feature 050 tasks](../specs/050-psql-metacommands-and-watch-mode/tasks.md)
- **Focused verification.** Six regressions failed on the baseline. The
  corrected build passed 16 watch checks, seven error-location checks
  and 17 refresh checks, plus workspace lint across all features and
  targets. The checks include failed history, stopped watch, prompt
  ownership and tabs at equal revisions.
- **Owned macOS arm64 PTY with PostgreSQL 18.7.** A 12-second watch first
  read a synthetic row. Renaming its source column caused the next tick
  to report a real PostgreSQL position. The baseline moved the unrelated
  draft's caret from column 3 to column 8 and focused the editor. The
  corrected build showed the watched-query note, kept the caret at
  column 3 and kept focus out of the editor. The watch stopped and both
  PTYs exited zero. The unrelated draft bytes stayed intact.

## Wave 88 - Bound cloud provider output capture - 26 November 2026

- **W10 / 011 T006.** Direct and Windows Azure CLI MSI launches share 1 MiB
  stdout and 64 KiB stderr capture limits. Both pipes drain concurrently
  through the existing timeout. A successful command with oversized stdout
  refuses credential extraction. Failed commands retain their exit status
  and remedy, and incomplete stderr is discarded.
  [Feature 011 tasks](../specs/011-cloud-identity/tasks.md)
- **Local verification.** Thirty-two provider checks passed, covering byte
  boundaries, interrupted reads, timeout and diagnostic behavior. Four
  integration checks passed, including authentication on disposable
  PostgreSQL 18.7 over TLS using a synthetic configured provider.
- **Hosted version probe.** The exact `5f509ca` dispatch passed 17 CI jobs.
  On Windows Server 2025 x64 (`windows-2025-vs2026`, image `20261116.315.1`,
  OS build `10.0.26100.0`), the registered Azure CLI MSI `2.93.0` matched
  both the package control and automatic Entra fallback. The bare program
  reported `missing-program`. The provider code, lockfile, CI workflow
  and version probe match the integrated branch. Live cloud authentication
  remains open.
  [Windows version receipt](https://github.com/tkomane/ignatius/actions/runs/45726234438/job/139596697655)

## Wave 87 - Keep drafts cleared while recovery is pending - 26 November 2026

- **W10 / 043 T013.** Accepting a pending crash journal preserves a live
  modified file-backed draft whose text is empty or only whitespace. The
  same set of edits counts toward capacity and is appended to the recovered
  tabs. If the two sets exceed the tab limit, the current workspace and the
  journal remain available. [Feature 043 tasks](../specs/043-session-state-and-crash-recovery/tasks.md)
- **Focused verification.** The baseline omitted cleared drafts and bypassed
  capacity refusal. Both regressions passed with the fix, along with all 18
  focused restore tests and nine recovery executable contracts.
- **Owned macOS arm64 PTYs.** An earlier synthetic journal remained intact
  while the recovery prompt was open. The baseline lost the cleared and
  whitespace-only live drafts after `Ctrl+K r`. Both fixed trials retained
  their exact text, path, cursor and modified state beside the recovered
  tab. The saved file bytes were unchanged and all four PTYs exited zero.

## Wave 86 - Resolve reviewed edits on the query session - 26 November 2026

- **W03 / 023 T022.** The query backend resolves reviewed edits using its own
  search path and temporary schema. `pg_temp` resolves to its physical schema.
  The lookup serializes with user SQL and reports the transaction state if
  discovery fails. The object tree keeps its independent read connection.
  [Feature 023 tasks](../specs/023-cell-update/tasks.md)
- **Focused verification.** Eleven workbench checks passed, including stale
  lookup rejection, the single execution effect and transaction reporting.
  On disposable PostgreSQL 18.7, the direct `pg_temp` regression failed
  to resolve its relation on `2ee0040` and passed with the fix. A separate
  server-backed check confirmed open and failed transaction states on
  lookup errors and verified explicit rollback restored autocommit.
- **Owned macOS arm64 PTYs with PostgreSQL 18.7.** On the baseline both
  temporary-table spellings refused discovery with separate query and tree
  backend PIDs. Each fixed trial displayed the physical schema and complete
  bound SQL. After confirmation the retained result showed the previous value
  and a write counter of zero. An explicit requery showed the replacement
  value and a trigger-maintained write count of one. Both PTYs exited zero.

## Wave 85 - Keep refresh errors on the retained query - 26 November 2026

- **W02 / 024 T022.** A position-bearing F6 failure identifies the retained
  query as the source of the server position. The workbench keeps the
  unrelated draft, editor caret and current focus in place. The reducer
  retains the server diagnostic and records one failed history outcome.
  [Feature 024 tasks](../specs/024-retained-result-refresh/tasks.md)
- **Focused verification.** The regression failed on `2ee0040` by assigning
  character 8 of the retained SQL to the active draft. All 16 focused
  refresh tests and seven error-location tests passed with the correction.
- **Owned macOS arm64 PTY with PostgreSQL 18.7.** The initial query selected
  an owned test row. With an unrelated file active, renaming its source
  column on the disposable server caused F6 to report the column error.
  The baseline moved the editor caret from column 3 to 8 and took focus.
  The fixed workbench displayed the retained-query location note, left
  the caret at column 3 and kept focus out of the editor. The PTYs exited
  zero and the draft file bytes remained intact.

## Wave 84 - Check the bundled Google Cloud CLI interpreter directly - 26 November 2026

- **W06 / 011 T005.** The account-free dispatch at `ac53497` ran the
  checksum-verified Google Cloud CLI `594.0.1` Windows x64 archive's
  bundled interpreter with `-S`, its verified `lib/gcloud.py` and fixed
  version arguments. It reported `bundled-python=version-matched` on
  Windows Server 2025 x64, `windows-2025-vs2026` image `20261116.315.1`
  and OS build `10.0.26100.0`. The same run observed the stock
  `missing-program` result and the packaged wrapper's matching version.
  [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45716059236/job/139562288603)
  [Feature 011 tasks](../specs/011-cloud-identity/tasks.md)
- **Verification.** PowerShell parsing and synthetic checks for the worker
  environment, argument boundaries and version JSON passed. The exact
  hosted dispatch passed all 17 CI jobs, including the Windows probe
  and standard tests. The scheduled fixture-drift job skipped.
  [Hosted CI run](https://github.com/tkomane/ignatius/actions/runs/45716059236)
- **Provider acceptance.** The receipt covers the pinned archive's fixed
  version command. An automatic Windows GCP route still needs trusted
  package discovery and a supportable startup contract. Live Cloud SQL
  IAM requires a controlled database test.

## Wave 83 - Verify Google Cloud CLI archive launch on Windows x64 - 26 November 2026

- **W06 / 011 T004.** The fresh Windows Server 2025 x64 dispatch at
  `0ec9ce1` tested Google's bundled-Python archive `594.0.1` after verifying
  its published SHA-256. On `windows-2025-vs2026` image `20261123.321.1`
  and OS build `10.0.26100.0`, the built-in direct route reported
  `missing-program`. The separate packaged `gcloud.cmd` control reported
  the exact pinned version. Both used fresh account-free profiles and fixed
  version commands.
  [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45711578601/job/139549559128)
  [Google's archive and checksum table](https://docs.cloud.google.com/sdk/docs/downloads-versioned-archives)
  [Feature 011 tasks](../specs/011-cloud-identity/tasks.md)
- **Verification.** The initial dispatch was canceled while the standard
  Windows tests were stalled before the probe. The retry ran the probe
  immediately after compilation and passed all 17 CI jobs, including the
  full Windows test suite. The scheduled fixture-drift job skipped.
  [Initial dispatch](https://github.com/tkomane/ignatius/actions/runs/45708716852)
  [Successful retry](https://github.com/tkomane/ignatius/actions/runs/45711578601)
- **Provider acceptance.** A supported direct GCP launch for this Windows
  archive and controlled live Cloud SQL IAM authentication remain open.
- **Merged at `8dce1ff`.** Hosted CI and CodeQL passed before and after merge.
  [PR #160](https://github.com/tkomane/ignatius/pull/160)
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45715569046)
  [Main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45715569093)

## Wave 82 - Resolve temporary tables for reviewed cell edits - 25 November 2026

- **W03 / 023 T021.** An unqualified temporary table resolves at its
  effective position in the current session's relation search path. The
  cell-edit review uses the resolved schema, relation and primary key.
  [Feature 023 tasks](../specs/023-cell-update/tasks.md)
- **Live PostgreSQL 18.7.** With the default search path, the `e8fd6ff`
  regression could select a row from a temporary table and then failed
  to resolve the relation for editing. The fixed test resolved the
  physical temporary schema, read the original value after preparing
  the update, executed the reviewed statement once, and verified a
  one-row outcome and the new value.
- **Merged at `bd03b4b`.** Hosted CI and CodeQL passed before and after merge.
  [PR #159](https://github.com/tkomane/ignatius/pull/159)
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45710961381)
  [Main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45710961498)

## Wave 81 - Verify the installed Windows AWS CLI launch - 25 November 2026

- **W06 / 011 T003.** The opt-in Windows Server 2025 x64 dispatch at
  `732a882` used the built-in AWS provider's direct launch and raw output
  with `aws.exe --version`. AWS CLI `2.40.3` matched installed MSI
  `2.40.3.0` on `windows-2025-vs2026` image `20261116.315.1`
  and OS build `10.0.26100.0`. The probe used a fresh account-free worker
  and a synthetic TLS-required target.
  [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45705066295/job/139524815561)
  [Feature 011 tasks](../specs/011-cloud-identity/tasks.md)
- **Verification.** All 24 local workflow contracts, workflow lint and
  PowerShell parsing passed. The exact hosted dispatch passed all 17 CI
  jobs and the opt-in Windows step. The scheduled fixture-drift job skipped.
  [Hosted CI run](https://github.com/tkomane/ignatius/actions/runs/45705066295)
- **Provider acceptance.** Controlled live Entra, AWS and GCP authentication
  remains open. [Google Cloud CLI archive evidence](#wave-83---verify-google-cloud-cli-archive-launch-on-windows-x64---26-november-2026)
- **Merged at `221d704`.** Hosted CI and CodeQL passed before and after merge.
  [PR #158](https://github.com/tkomane/ignatius/pull/158)
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45709347024)
  [Main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45709346886)

## Wave 80 - Retire watch state on profile switch - 25 November 2026

- **W02 / 050 T009.** Accepting a connection switch clears the active
  `\watch` and the previous result's SQL with the rest of that session's
  state. The next timer has no old work to run. Bare `\watch` can use SQL
  once an execution completes on the current connection.
  [Feature 050 tasks](../specs/050-psql-metacommands-and-watch-mode/tasks.md)
- **Focused checks.** On `e8fd6ff`, a synthetic old timer and a fresh bare
  watch each emitted the previous profile's SQL. That run contacted no
  database. All three regressions passed with the fix, including the busy
  picker refusal that preserves the current watch.
- **Owned PTY on macOS arm64.** Two read-only profiles pointed to different
  databases in the disposable PostgreSQL 18.7 local fixture. PostgreSQL
  activity confirmed two runs on the first profile and no old runs over
  the observation periods on the second. The workbench refused bare
  `\watch` before a query on the new profile. A new query then ran on that
  profile and bare watch repeated that SQL. `Ctrl+Q` exited zero.
- **Merged at `67ddcc7`.** Hosted CI and CodeQL passed before and after merge.
  [PR #157](https://github.com/tkomane/ignatius/pull/157)
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45707533497)
  [Main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45707533545)

## Wave 79 - Recover cleared file-backed drafts - 25 November 2026

- **W10 / 043 T012.** An empty or whitespace-only file-backed draft now
  qualifies for checkpointing and recovery. The workbench restores its text,
  file association and modified marker. Status counts it. When SQL restore
  has no text to emit, it directs the operator to lossless JSON restore and
  leaves the journal available.
  [Feature 043 tasks](../specs/043-session-state-and-crash-recovery/tasks.md)
- **Local checks.** On the `e8fd6ff` base, the unit regression could not
  checkpoint a lone cleared file and the CLI reported zero recoverable
  buffers for a prewritten journal. The fix passed 1,896 library tests
  and nine recovery binary contracts, including preservation of the saved
  file and the journal after headless export.
- **Owned PTY on macOS arm64.** After clearing a synthetic one-byte file and
  terminating the test process, the base build discarded the pending
  journal on startup. The fixed build reported one buffer and exported
  exact JSON; its next launch offered recovery, and `Ctrl+K r` restored the
  editor with the original path, empty text and cursor at zero, still
  modified. `Ctrl+Q` exited zero. The saved file held its original byte.
- **Merged at `fbe0c68`.** Hosted CI and CodeQL passed before and after merge.
  [PR #156](https://github.com/tkomane/ignatius/pull/156)
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45705550168)
  [Main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45705550348)

## Wave 78 - Launch the built-in Entra provider through the Windows MSI - 25 November 2026

- **W06 / 011 T002.** The Windows x64 built-in `entra` route tries a native
  `az` spawn and falls back only after its missing-program error. It uses the
  standard x64 MSI in the Program Files known folder when its `wbin` is on
  PATH. The selected process retains the existing TLS, credential output and
  deadline boundaries. Configured providers retain their ordinary path.
  [Feature 011 tasks](../specs/011-cloud-identity/tasks.md)
- **Focused verification.** The direct zero-timeout fixture received the
  wrong timeout diagnostic in the draft and the original missing-program
  diagnostic after correction. All 34 focused provider and picker checks
  passed on macOS arm64. The full local verifier reported 2,382 passes
  across 54 summaries on PostgreSQL 18.7 plain and verified TLS. The local
  socket case and local `cargo-deny` skipped.
- **Hosted Windows x64.** The opt-in dispatch at `fc221a2` completed all
  17 CI jobs with the scheduled fixture drift job skipped. On
  `windows-2025-vs2026` image `20261116.315.1`, Azure CLI MSI `2.93.0` returned
  `version-matched` for both its direct control and the production launcher,
  and `missing-program` for bare `az`. The actual directory-junction and
  zero-timeout tests passed on Windows. The version probe used an account-free
  synthetic TLS-required target. [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45695897697/job/139493085072)

## Wave 77 - Verify the Windows Azure CLI MSI launch - 25 November 2026

- **W06 / 011 T001.** The opt-in CI dispatch at `620e6e2` ran the existing
  provider subprocess with a synthetic TLS-required target and version-only
  commands. On Windows Server 2025 x64 (`windows-2025-vs2026`, image
  `20261116.315.1`), bare `az` on the MSI path gave the missing-program
  diagnostic. The packaged interpreter reported the installed MSI version
  `2.93.0`. [Windows job and receipt](https://github.com/tkomane/ignatius/actions/runs/45691294548/job/139477135355)
  and [Feature 011 tasks](../specs/011-cloud-identity/tasks.md).
- **Local check.** All 24 workflow contracts and the workflow and PowerShell
  syntax checks passed. Reviewed synthetic controls covered both receipts,
  wrong versions, an unexpected launcher, empty test selection and worker
  cleanup. The selected [hosted CI run](https://github.com/tkomane/ignatius/actions/runs/45691294548)
  passed 17 jobs, including the opt-in step in the Windows job. The
  scheduled fixture-drift job skipped.
- [PR #154](https://github.com/tkomane/ignatius/pull/154) merged at `346fc71`.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45694922488) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45694922471) passed.

## Wave 76 - Make sending-review disclosures readable - 25 November 2026

- **W09 / 018 T042.** Clipboard destination, write-only behavior and
  unconfirmed acceptance, the analyzed-plan target, both permissions
  advisories and the named-parameter text and history disclosures now use
  undimmed body text. The real overlay assertion failed for all eight
  disclosures on the baseline. The fix passed 48 focused overlay, viewport
  and confirmation checks. [Feature 018 tasks](../specs/018-clipboard-copy/tasks.md#w09-sending-review-disclosure-contrast---25-november-2026)
- **Synthetic rendering.** On macOS arm64 with Homebrew Rust 1.100.0,
  four Dark Ratatui buffers and their rasterizations showed only the
  disclosure styles changing, across 541 cells on nine rendered rows.
  Rasterized foreground contrast increased from 2.98:1 to 11.04:1.
  Visual inspection covered the destination and acceptance text, query
  previews, action rails and parameter input layout. W08 hand use
  in native terminals remains open.
- **W04 clipboard privacy at the base.** An owned macOS arm64 PTY ran
  `6c162ee`, which has the same Git tree as merged `8a0a1a1`, against the
  PostgreSQL 18.7 `verify-full` fixture with debug logging enabled. The copy
  review showed only metadata for a server-generated synthetic result. Escape
  emitted zero OSC 52 packets. Confirm emitted one PTY-captured packet whose
  decoded payload matched the visible result. The result was absent from the
  active debug log and history. `Ctrl+Q` exited zero. The PTY combined stdout
  and stderr.
- [PR #153](https://github.com/tkomane/ignatius/pull/153) merged at `205ef7b`.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45690637476) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45690637524) passed.

## Wave 75 - Reconcile M16 and M18 merge evidence - 25 November 2026

- **W01 / M16 Feature 062 T020.** [PR #123](https://github.com/tkomane/ignatius/pull/123)
  and merged `a59690d` have the same source tree. The PR and the exact merge
  commit each passed CI and all three CodeQL analyses. The separate aggregate
  CodeQL check for the PR reported neutral. [Feature 062 tasks](../specs/062-editorial-tui-aesthetic-and-atelier-themes/tasks.md)
- **W01 / M18 Feature 064 T011.** [PR #143](https://github.com/tkomane/ignatius/pull/143)
  and merged `b65a099` have the same source tree. The PR records successful
  local plain and verified-TLS verification against PostgreSQL 18.7. The local
  socket, Gitleaks and `cargo-deny` checks skipped. The PR and the exact merge
  commit passed CI and all three CodeQL analyses, with hosted socket,
  repository secret and dependency checks executed. Both historical main runs
  skipped the scheduled fixture-drift comparison. [Feature 064 tasks](../specs/064-tactile-craft-motion-and-devsecops/tasks.md)
- [PR #152](https://github.com/tkomane/ignatius/pull/152) merged at `8a0a1a1`.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45688530082) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45688530054) passed.

## Wave 74 - Describe the configured authentication provider - 25 November 2026

- **W06 / 017 T001.** Startup and the profile picker use display facts from the
  validated authentication registry. An exact-key configured override retains
  its own executable, output format and remedy, with its arguments hidden and
  its lifetime left to the provider. Default entries retain their vendor
  details. The baseline reproduced the wrong stock label for configured
  `entra`. All 31 focused cloud, picker and connection-details tests passed
  with the fix. [Feature 017 tasks](../specs/017-connection-trust-surface/tasks.md)
- **Owned macOS PTY.** The local arm64 binary at `654e062` plus the provider
  changes used Homebrew Rust 1.100.0 and disposable PostgreSQL 18.7 over
  `verify-full`. Startup with the configured `entra` extracted JSON. A picker
  switch to the configured `aws` used standard output. Both displayed the
  configured label and extraction rule. Reopening details left the call
  count at two. The synthetic credential and private argument marker were
  absent from the capture, and `Ctrl+Q` exited zero. Live cloud account
  evidence remains open.
- [PR #151](https://github.com/tkomane/ignatius/pull/151) merged at `114c3b6`.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45686477095) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45686477149) passed.

## Wave 73 - Restore the active editor draft - 25 November 2026

- **W10 / 043 T011.** Crash recovery maps the journal's active position
  through the empty scratch-tab filter. A retained draft keeps focus. An
  omitted active tab selects the next retained tab, with the last retained
  tab as the fallback. Both regression tests failed against the old behavior
  and 27 focused recovery tests plus eight binary contracts passed with the
  fix. [Feature 043 tasks](../specs/043-session-state-and-crash-recovery/tasks.md#w10-recovery-follow-up-2026-11-25)
- **Owned macOS PTY.** At `36d7ae2` plus the recovery changes, the local
  arm64 binary built with Homebrew Rust 1.100.0 opened a synthetic recovery
  capsule using an absent Unix-socket target. `Ctrl+K r` restored `[draft A,
  draft B]`, focused A with its SQL intact and wrote a matching checkpoint.
  `Ctrl+Q` exited zero. Native terminal hand use remains a separate gate.
- **Integration baseline.** The base `36d7ae2` passed post-merge
  [CI](https://github.com/tkomane/ignatius/actions/runs/45675384844) and
  [CodeQL](https://github.com/tkomane/ignatius/actions/runs/45675384922) before
  this work began.
- [PR #150](https://github.com/tkomane/ignatius/pull/150) merged at `74fc853`.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45684278277) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45684278181) passed.

## Wave 72 - Review readability and release authorization - 25 November 2026

- **W09 J5 / 018 T041.** Generated UPDATE reviews show the primary-key
  identity, value-handling explanation and prior-SELECT notice at full
  body-text contrast. The buffer assertion failed on the old primary-key
  style and passed with the fix. All 43 focused review, confirmation, privacy
  and showcase checks passed. The Dark showcase's rendered foreground
  contrast for those rows rose from 2.98:1 to 11.04:1. Comparing all 14
  captured scenes and the regenerated raster confined the changes to those
  three rows. Independent visual QA inspected the still. W08/J5 hand use in
  native terminals remains open. [T041](../specs/018-clipboard-copy/tasks.md#w09-generated-update-review-readability-2026-11-25)
  and [reviewed UPDATE still](assets/screenshots/reviewed-update.png).
- **W11/W13.** The owner checklist gives the approved workflow certificate
  identity and the GitHub OIDC issuer separate fields. It puts authorization
  for the exact signing and attestation actions before generation and requires
  independent verification and separate publication approval. Canonical
  retention, exact trust identities and Feature 008 T033/T035 remain open.
  [Owner checklist](operations/release.md#owner-release-decision-checklist-adr-0008)
- **Local full verifier.** `cargo --locked xtask verify` passed on the working
  copy based on `58860e7` with macOS 27.2.1 arm64, Homebrew Rust 1.100.0 and
  disposable PostgreSQL 18.7 plain and verified TLS. The harness reported
  2,371 passes across 54 summaries, including a semantic Unix-socket skip.
  The base commit `58860e7` also passed [main CI](https://github.com/tkomane/ignatius/actions/runs/45647175285)
  and [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45647175261).

## Wave 71 - Roadmap evidence and resource boundaries - 25 November 2026

- **M19 / 065 T009.** [PR #147](https://github.com/tkomane/ignatius/pull/147)
  merged at `98327c5`. Its head `baa821b` and the merge commit have the same
  Git tree. On macOS 27.2.1 arm64 with Homebrew Rust 1.100.0, the local
  `cargo --locked xtask verify` passed against disposable PostgreSQL 18.7
  plain and verified TLS. The harness reported 2,371 passes across 54
  summaries, including one semantic Unix-socket skip. The 24 documentation
  contracts and the deterministic showcase and motion buffer checks passed.
- **W05 hosted evidence.** At merged `98327c5`, 17 CI jobs and all three CodeQL
  analyses passed. The job steps confirm plain and verified-TLS coverage for
  PostgreSQL 14-18 and a real PostgreSQL 18 Unix socket on Linux. The matrix
  also passed all three platform test jobs and the Rust 1.90 minimum-version
  check. The scheduled PostgreSQL fixture-drift comparison skipped on the push.
  [Main CI](https://github.com/tkomane/ignatius/actions/runs/45557188538) and
  [main CodeQL](https://github.com/tkomane/ignatius/actions/runs/45557188520).
- **W10-008.** The codec can collect multiple complete messages already in
  its read buffer and queue that batch before delivery to the application.
  The retained-result allowance starts after driver delivery. The contract
  now records the 1 MiB candidate-cell refusal and the distinct 64 KiB notice
  message rule. All six retained-result contracts passed on the local plain
  fixture, including count-only dropping and complete streaming output.
  [Operational resource bounds](../specs/001-foundation-vertical-slice/contracts/operational-resource-bounds.md#incoming-driver-allocation-boundary)
- **W11 / 008 T033.** The existing local copy of `ci/44721590021-1` verified
  against its recorded manifest and all three archive checksums. Its record
  validates as `blocked` and `release check` returned exit 1 with eight issues.
  All three targets record signatures and provenance as `not-configured`.
  GitHub confirmed the [rehearsal aggregate](https://github.com/tkomane/ignatius/actions/runs/44721590021/artifacts/14622777105)
  was available on 25 November and expires on 27 November 2026 at 12:57:04
  SAST. [Candidate review and owner decisions](operations/release.md#current-candidate-review)

## Wave 70 - Product identity, kinetic motion, live theme previews and showcase - 25 November 2026

Feature 065 (`065-terminal-workbench-identity-and-kinetic-ux`, milestone M19)
reframed Ignatius's product identity around a fast, full-powered terminal
PostgreSQL workbench and added kinetic transitions, live palette theme previews,
floating modal shadows, and an expanded animated showcase across PRs #144-#147:

- **PR #144, reframed product identity and gleaming boot reveal.** Updated
  `TAGLINE` and `IDENTITY_LINE` (`"the PostgreSQL workbench for your terminal"`)
  in `src/branding.rs`, CLI `--help`, `docs/product/vision.md`, and
  `docs/product/personas-and-jobs.md`; added the 2-cell gleaming `Token::Focus`
  crest (`is_gleam_col`) and progressive tagline reveal in
  `src/ui/widgets/banner.rs`.
- **PR #145, kinetic transitions, luminous curtain seam, and workbench polish.**
  Added `FocusPulse` (`240 ms`), `TabGlide` (`260 ms`), and `PlanSweep`
  (`420 ms`) `OutCubic` transitions in `src/ui/motion.rs` and `src/app/update.rs`,
  a luminous `Token::Focus` truecolour leading seam on `ThemeCurtain` in
  `src/ui/layout.rs`, an Objects tree overflow hairline scrollbar and
  highlighted filter matches (`src/ui/widgets/objects.rs`), a 5-cell phosphor
  heartbeat tail, Results row-gutter settle shimmer, and right-aligned
  `row/total · col_name` coordinate readout (`src/ui/widgets/results.rs`), and
  Editor line-count titles with `[modified]`/`[focused]` badges
  (`src/ui/widgets/editor.rs`).
- **PR #146, live palette theme previews, floating modal shadows, and Plan KPI
  strip.** Added `PaletteCommand::SelectTheme` and live mini-workbench
  previews (`render_theme_preview`) for `Theme: ...` entries in `Ctrl+P`
  (`src/app/palette.rs`, `src/ui/widgets/palette.rs`), 1-cell architectural
  drop shadows (`paint_overlay_shadow`) clamped inside body bounds for floating
  overlays (`src/ui/layout.rs`), and a top summary KPI strip (`Nodes`,
  `Planning`, `Execution`, `Hotspot`) in `src/ui/widgets/overlays.rs`.
- **PR #147, 6 animated APNGs, hero SVGs, and README rewrite.**
  Updated `src/ui/acceptance/tests.rs` so the Objects tree overflows with its
  hairline scrollbar and verified assertions for Editor line counts, Results
  coordinate cues, and Plan KPI strip; added `motion_format_and_plan()` and
  `motion_palette_themes()`; re-rendered and visually inspected all 14 2x
  showcase stills (`docs/assets/screenshots/*.png`) and all 6 looping APNGs +
  `-still.png` posters (`boot-reveal`, `run-and-settle`, `cancel-honestly`,
  `theme-curtain`, `format-and-plan`, `palette-themes`); updated
  `docs/assets/banner-dark.svg` and `banner-light.svg` (`The PostgreSQL
  workbench for your terminal.` + 2x2 capability pills, Quick Look inspected);
  rewrote `README.md` with plain, punchy workbench framing and all 6 motion
  `<picture>` blocks; and added Feature 065 `spec.md`, `plan.md`, `tasks.md`,
  `CHANGELOG.md`, and `docs/product/roadmap.md` records.
- **Evidence boundaries and open gates.** Local verification runs on macOS
  arm64 against disposable PostgreSQL 18.7 plain (`127.0.0.1:55432`) and
  verified-TLS (`localhost:55433`) fixtures, with Unix socket tests skipped
  when `IGNATIUS_TEST_PG_SOCKET_URI` is unset, `cargo-deny` skipped if absent
  from `PATH`, and `gitleaks` Docker container skips noted in linked worktrees
  whose `.git` directory lives outside `/repo`. Hosted CI covers Linux, macOS,
  Windows, MSRV `1.90.0`, and PostgreSQL 14-18. Open Wave 64 human Warp,
  VoiceOver/NVDA, Windows 11, Linux desktop, live cloud-provider, and ADR-0008
  owner release signing/provenance/ruleset gates remain unchanged and open.

## Wave 69 - Tactile craft, cancellable benchmarks, DevSecOps gate and showcase - 24 November 2026

Feature 064 (`064-tactile-craft-motion-and-devsecops`, milestone M18) closed the
open Wave 68 benchmark cancellation, security reproducibility, contrast test,
doc drift, and plan-bottleneck gaps across PRs #138-#143.

- **PR #138 & #140, reproducible `cargo xtask security` gate and hygiene
  contracts.** Added `cargo xtask security` (`xtask/src/security.rs`,
  `xtask/src/security/tests.rs`, `xtask/src/tests.rs`), parsing pinned
  `actionlint`, `zizmor`, and `gitleaks` `@sha256:` image digests directly from
  `.github/workflows/ci.yml` with zero duplicated hashes and stripping ANSI CSI
  sequences (`strip_ansi`) before token-boundary checks on `gitleaks` output.
  Hardened `tests/workflow_contract.rs` to enforce sidecar `tests.rs` placement,
  byte-identical `AGENTS.md` and `CLAUDE.md`, and single-source digests.
  Reconciled `specs/025-gui-grade-experience/contracts/presentation.md`
  (`## Quiet chrome` header yield order) and documented `cargo xtask security`
  plus truthful `main` ruleset (`22835887`) status in
  `docs/operations/local-development.md` and `docs/operations/verification.md`.
- **PR #139, cancellable gate-safe benchmarks and production CLI write gating.**
  Drained server EOF with `Interrupted` handling in
  `vendor/tokio-postgres/src/cancel_query_raw.rs` and bounded
  `CancelHandle::cancel` to 5 seconds in `src/postgres/session.rs`. Added
  `BenchmarkCancelHandle` (`src/postgres/bench.rs`), installing `CancelHandle`
  only while holding `user_sql_gate` inside `execute_timed_statement`, clearing
  before `ROLLBACK`, dropping the mutex before `.await`, always running `ROLLBACK`
  when `rollback = true` on `57014` or any error, and skipping Query B on
  cancel. Wired retryable `Ctrl+C` (`QueryBenchState::cancelling`), truthful
  status text, and `--allow-write` production gating on `ignatius bench`
  (`src/cli/mod.rs`), verified by live PostgreSQL tests in
  `tests/bench_session_contract.rs` and `tests/bench_contract.rs`.
- **PR #141, truthful motion extensions, SQL bracket highlighting and 4.5:1
  contrast pins.** Added `FormatRipple` (`360 ms`), `NoticeSettle` (`480 ms`),
  and `BenchSettle` (`480 ms`) in `src/ui/motion.rs` and `src/app/update.rs`;
  added SQL-aware `matching_delimiter` (`src/query/highlight.rs`) skipping
  strings/comments/quoted identifiers; added statement gutter ripples, tab
  pills, and `Token::Border` split dividers (`editor.rs`), hairline `┃`/`│`
  scrollbars, width-safe inline sort chevrons (`▴`/`▾`), and inset running
  surfaces with `keycap(Focus)` cancel hints (`results.rs`), plus footer
  `NoticeSettle` tinting. Closed the Wave 68 contrast test gap in
  `src/ui/theme/tests.rs` by enforcing `>= 4.5:1` (`>= 7.0:1` high-contrast)
  across all four surfaces for every non-border token in all seven built-in
  themes, removed unused `tls_appearance` and `Glyphs::meter`, and synced
  `docs/design/theme-tokens.md` and `docs/design/icons-and-motion.md`.
- **PR #142, exclusive plan bottleneck micro-bars, palette cards and studio
  modals.** Added `PlanNode::exclusive_time_ms`, `exclusive_cost`, and
  `share_of_root` (`src/query/plan.rs`) and switched `attention_score` to
  exclusive self time/cost so attention marks the true bottleneck node; added
  5-cell proportional micro-bars (`━━━──`) while preserving unclipped badges,
  `self time`/`self cost` in `render_plan_detail`, and `heartbeat_line` loading
  states. Upgraded command palette match highlighting (`Token::Focus`),
  `SurfaceAlt` SQL preview cards, and divider scroll thumbs (`┃`). Unified
  modal table headers (`modal_table_header_row`), colored benchmark deltas,
  `BenchSettle` wiring (`src/ui/layout.rs`), `render_chords` recessed keycaps,
  `render_structured_inspector` indent guides and `Path` strip, and
  `render_sending_review` bottom-rail key highlights.
- **PR #143, Wave 2 showcase, hero banners and editorial README.** Refined
  showcase fixtures in `src/ui/acceptance/tests.rs` (inline `amount_cents ▾`
  sort chevron, SQL bracket match on `('paid', 'pending')`, multi-tab pills on
  `workbench-atelier` and `workbench-paper`, non-root `Sort` exclusive-time
  bottleneck and micro-bars on `plan-explorer`, 36-entry `palette-preview` with
  scroll thumb and SQL card) and added `motion_boot_reveal()` rendering real
  `render_banner` frames. Re-rendered and visually inspected all 14 showcase
  stills and all 4 animated APNGs + `-still.png` posters (`boot-reveal`,
  `run-and-settle`, `cancel-honestly`, `theme-curtain`), elevated
  `docs/assets/banner-dark.svg` and `banner-light.svg` with the studio
  specification matrix, rewrote `README.md`, and added Feature 064 spec, plan,
  tasks, changelog, and roadmap records.
- **Evidence boundaries and open gates.** Local verification runs on macOS
  arm64 against disposable PostgreSQL 18.7 plain (`127.0.0.1:55432`) and
  verified-TLS (`localhost:55433`) fixtures, with Unix socket tests skipped
  when `IGNATIUS_TEST_PG_SOCKET_URI` is unset, `cargo-deny` skipped if absent
  from `PATH`, and `gitleaks` Docker container skips noted in linked worktrees
  whose `.git` directory lives outside `/repo`. Hosted CI covers Linux, macOS,
  Windows, MSRV `1.90.0`, and PostgreSQL 14-18. Open Wave 64 human Warp,
  VoiceOver/NVDA, Windows 11, Linux desktop, live cloud-provider, and ADR-0008
  owner release signing/provenance/ruleset gates remain unchanged and open.

## Wave 68 - Living surfaces, supply-chain audit and a quieter README - 23 and 24 November 2026

Feature 063 (`063-living-surfaces-and-truthful-motion`, milestone M17) was
specified, built by parallel agents in isolated worktrees, independently
reviewed per pull request, and merged on hosted green CI.

- **PR #130, supply-chain hardening.** CI audits every workflow, local action
  and the Dependabot policy with offline, digest-pinned zizmor 1.32.0; workflow
  scripts take expression values only through `env:`; contract tests enforce
  checkout credential removal on every step form and digests on every literal
  image; Dependabot version updates wait seven days. Owner-only follow-ups:
  decide the release-candidate cache restores (an accepted zizmor exception in
  `.github/zizmor.yml`), add `GitHub Actions security audit` to the `main`
  ruleset, require PostgreSQL 15-17 and CodeQL or correct the "Code scanning:
  Blocking" row, and choose how the actionlint, Gitleaks and zizmor digests are
  refreshed.
- **PR #131, motion core and theme curtain.** `src/ui/motion.rs`, `Theme::mix`,
  a motion clock advanced only by `Message::MotionFrame`, a separate 33 ms
  ticker with at most one frame in flight, and a hard-edge curtain whose rails
  change on frame 0. Motion holds still under every prompt, review and armed
  dashboard confirmation. The focus sweep and the overlay arrival fade were cut
  after design review.
- **PR #133, workbench consumers and polish.** Result settle on the status
  word, a heartbeat comet that never implies progress, the identity line
  "a quiet instrument for PostgreSQL" in `src/branding.rs`, overlay-aware footer
  keys that keep Esc longest, header safety capsules at every width and
  density, a merged toolbar sort segment, the compact-density header hit-test
  fix, and doc drift fixes for the header labels and boot reveal timing.
- **PR #134, overlay depth.** Static recession behind blocking overlays (never
  the rails, never in ASCII), the three-tier badge grammar in modals,
  content-fitted modals, plan rows with tree chevrons, and a glyph-tier search
  prompt.
- **Wave 3 showcase and README.** Fixtures now agree with production (14 rows,
  a real local sort, real completion details, the production 42703 diagnostic),
  all 14 stills were re-rendered and inspected, three animated captures
  (`docs/assets/motion/run-and-settle`, `cancel-honestly`, `theme-curtain`) are
  rendered from real buffers at fixed motion times with reduced-motion posters,
  the banner SVGs carry "A quiet instrument for PostgreSQL." and a truthful
  posture line, and the README was rewritten around how the product feels.
- **Production safety fixes (24 November 2026).** A design critique found that
  the benchmark overlay's `m` key turned rollback off and immediately re-ran the
  buffer with no production or write check, and review found that the advisory
  classifier called every `EXPLAIN` a read, so `EXPLAIN ANALYZE DELETE ...`
  skipped the production confirmation in the editor and `--allow-write` in
  `ignatius query`. Both are fixed: `EXPLAIN` options are read the way the
  server reads them and fail closed, `m` only switches the mode, and
  rollback-off writes are refused on production and read-only sessions.
- **Benchmark session safety (24 November 2026).** Benchmarks and analysed
  plan comparisons now hold the session's SQL gate for each run and ask the
  server before their first `BEGIN`, refusing to start inside a transaction;
  benchmark A and B run one after the other; and the benchmark overlay stays
  open while a run is in flight. A database test proves a workbench statement
  started mid-benchmark lands outside the benchmark's transaction.
- **Open: cancelling a running benchmark.** A benchmark run cannot be
  cancelled yet, so its overlay stays open until the run reports. A design has
  to get five things right, found across four review rounds of an attempt
  preserved in closed PR #132: wait for the server to close the cancel socket
  (the vendored `cancel_query_raw` returns after `shutdown()`, unlike libpq's
  `PQcancel`), with a bounded timeout; never hold anything the run needs while
  sending; send the token only while the benchmark holds the gate and is
  executing, relying on a per-iteration flag otherwise; keep the status
  truthful through retries and failed deliveries; and prove with a database
  test that a cancelled benchmark leaves the session outside a transaction
  with rows untouched.
- **Found and not fixed:** the built-in theme tests pin status inks (Focus,
  Success, Warning, Danger, Info, environment and transaction) at 3.0:1 for
  `dark`, `light`, `field-industrial` and `material`, while Principle XI says
  every non-border token is pinned at 4.5:1 (the current values all clear 4.5:1;
  the tests are weaker than the principle). The spec
  025 `presentation.md` quiet-chrome text predates the new header yield order;
  the plan explorer's attention marker scores inclusive time and so usually
  lands on the root node; `tls_appearance` and `Glyphs::meter` are unused.
- **Evidence boundaries.** Each merged PR passed `cargo --locked xtask verify`
  against disposable PostgreSQL 18.7 plain and verified-TLS fixtures on macOS
  arm64 (Homebrew rustc 1.100.0), with the Unix socket gate skipped
  (`IGNATIUS_TEST_PG_SOCKET_URI` unset), then hosted CI on Linux, macOS and
  Windows with PostgreSQL 14-18. Motion timing was checked by pty byte timing
  on macOS only. No hand-use check in Warp, Windows Terminal or Linux was made,
  and the open Wave 64 human acceptance and ADR-0008 owner release gates are
  unchanged.

## Wave 67 - Constitution v1.2.0 Principle XI and editorial craft iteration - 23 November 2026

- Amended `.specify/memory/constitution.md` (`1.1.0 -> 1.2.0`) to codify
  `### XI. Editorial craft and tactile restraint` and the `Visual tokens`
  constraint (zero raw `Color::Rgb` or `Color::Indexed` literals in production
  `src/ui/widgets/`), updated `specs/062-editorial-tui-aesthetic-and-atelier-themes/spec.md`,
  `docs/design/theme-tokens.md`, `docs/design/interaction-principles.md`, and
  `README.md`, and enforced both in `tests/documentation_matches_the_build.rs`
  (`constitution_editorial_craft_principle_and_widget_token_discipline`).
- Fixed the diagnostic caret-alignment regression in `src/ui/widgets/results.rs`
  (`render_error` switched to `Wrap { trim: false }` so `^` aligns directly
  under the failing SQL token and technical field indentation survives) while
  painting the error marker excerpt as a syntax-highlighted `SurfaceAlt` strip
  with underlined/bold `Token::Danger` token emphasis and bold `Ctrl+D` hint,
  and upgraded `render_grid` hairline rules with column-aligned `┼`/`+`
  T-junctions beneath every column divider.
- Upgraded `src/ui/widgets/editor.rs` (`render_completion` per-kind icons via
  `candidate_kind_icon`, icon-led `overlay_block_line` title, key-emphasized
  hints, and empty-editor placeholder parity using `inset_empty_area`, prefix
  icons, hairline rule, and `Theme::keycap(Token::Focus)`), shared SQL span
  helper `highlighted_sql_spans` in `src/ui/widgets/mod.rs`, `src/ui/widgets/palette.rs`
  (`purpose_icon` mapping, preview hairline separator above `SQL:` / `SQL: ...`,
  and semantic `Query:`/`Origin:` accenting while keeping selected/ordinary
  plain-text invariance intact), and `src/ui/widgets/overlays.rs` (`render_plan`
  multi-span `pane_block_line` header, `render_plan_detail` full-width
  `SurfaceAlt` `Selected:` strip, and `render_sending_review` icon header,
  recessed syntax-highlighted SQL strip, and full-width `SurfaceAlt` rail).
- Added unit assertions in sibling `tests.rs` files (`results/tests.rs`,
  `editor/tests.rs`, `palette/tests.rs`, `overlays/tests.rs`), re-captured all
  14 scenes with `scripts/render-showcase.py` (`CommitMonoNerdFontMono`), and
  visually inspected all 14 refreshed PNGs in `docs/assets/screenshots/`.
- Verified locally on macOS arm64 (`rustc 1.100.0`) against live PostgreSQL
  18.7 plain and TLS fixtures: `cargo --locked xtask verify` passed (`2,178`
  tests across `53` suites including `1,715` lib tests and all `431` `ui::`
  tests; `0` failed; `1` Unix-socket integration skip with
  `IGNATIUS_TEST_PG_SOCKET_URI` unset), standalone contract tests passed (`24`
  doc/constitution + `89` release + `8` session recovery + `4` theme + `16`
  workflow = `141` passed), `actionlint` passed, `diff -u AGENTS.md CLAUDE.md`
  matched byte-for-byte, and sidecar-test/dash checks passed.
- Open Wave 64 human Warp/VoiceOver/NVDA, Windows 11, Linux desktop, and
  ADR-0008 owner signing/provenance/publication gates remain unchanged and open.

## GitHub CI recovery and release hardening - 23 November 2026

- The weekly CI comparison found moved Docker Official Image indexes for
  PostgreSQL 16, 17 and 18. PR #127 refreshes the three reviewed indexes.
  Both the amd64 and arm64 child manifest digests match their earlier pins.
  The exact comparison shell matched all five reviewed indexes against the
  live registry. [Failed scheduled comparison](https://github.com/tkomane/ignatius/actions/runs/45177525315)
  and [pin review and hosted checks](https://github.com/tkomane/ignatius/pull/127).
- PR #126 put PostgreSQL 14 through 18 plain and verified-TLS contracts on every
  pull request, added a manual opt-in for the weekly drift check, and separated
  scheduled, manual and push concurrency. All 16 runnable CI jobs and all
  three CodeQL analyses passed before merge.
  [Hosted CI](https://github.com/tkomane/ignatius/actions/runs/45196955442)
  and [CodeQL](https://github.com/tkomane/ignatius/actions/runs/45196955365).
- The pin branch passed the full macOS arm64 verifier using disposable
  PostgreSQL 18.7 plain and verified-TLS fixtures and a separate native 18.7
  Unix socket. Live arm64 Docker probes also covered seeded plain and
  verified-TLS queries and certificate name rejection on 16.16, 17.12 and 18.7.
- The disposable Compose fixtures bind both development ports to IPv4 loopback.
  CI checks the resolved bindings. GNU release archives, repeat builds and
  extracted-binary smoke tests use Ubuntu 24.04. Release preflight audits the
  locked workspace with all features and waits for the final PostgreSQL server
  before the Unix socket test. A new hosted release-candidate rehearsal and
  ADR-0008 release authorization remain open.

## Wave 66 - Editorial iconography, harmonized Atelier/Paper craft, Studio showcase and adaptive SVG branding - 23 November 2026

- Upgraded `GlyphTier::Nerd` in `src/ui/glyphs.rs` to pair the PostgreSQL Devicon
  brand glyph (`\u{e76e}`) with single-cell Codicon and Material Design symbols
  verified across `CommitMonoNerdFontMono` and `JetBrainsMonoNerdFontMono`.
- Harmonized the built-in `atelier` and `paper` palettes across all four surfaces
  in `src/ui/theme.rs`, italicized `Token::SyntaxComment` (`DIM | ITALIC`) and
  `Token::NullValue` (`ITALIC`) at `TrueColor` and `Indexed256` while having
  `Theme::surface_badge` strip `DIM | ITALIC` for upright badges, and dimmed
  unselected Objects tree indent guides in `src/ui/widgets/objects.rs` to `Token::Border`.
- Upgraded `SHOWCASE_AREA` (`124x34`, `GlyphTier::Nerd`) in `src/ui/acceptance/tests.rs`
  and rewrote `scripts/render-showcase.py` into a 2x Retina studio renderer with
  `CommitMonoNerdFontMono`, vector box-drawing and sparkline primitives, ambient
  gradient mats, dual-layer Gaussian window shadows, and Apple `NewYorkItalic` +
  `SFNS` window headers; visually inspected all 14 refreshed PNGs in
  `docs/assets/screenshots/`.
- Created adaptive editorial SVG wordmarks `docs/assets/banner-dark.svg` and
  `docs/assets/banner-light.svg` (Quick Look rasterization verified cleanly),
  updated `README.md` with `<picture>` adaptive dark/light hero banners and
  Atelier/Paper badges, and synced `docs/design/theme-tokens.md`,
  `docs/design/icons-and-motion.md`, and `docs/support/compatibility.md`.
- Verified locally on macOS arm64 (`rustc 1.100.0`) against live PostgreSQL
  18.7 plain and TLS fixtures: `cargo --locked xtask verify` passed (`2,171`
  tests across `53` suites including `1,710` lib tests; `0` failed; `1`
  Unix-socket integration skip with `IGNATIUS_TEST_PG_SOCKET_URI` unset),
  standalone contract tests passed (`23` doc + `88` release + `8` session
  recovery + `4` theme + `16` workflow = `139` passed), `actionlint` passed,
  `diff -u AGENTS.md CLAUDE.md` matched byte-for-byte, and sidecar-test/dash
  checks passed.
- Open Wave 64 human Warp/VoiceOver/NVDA, Windows 11, Linux desktop, and
  ADR-0008 owner signing/provenance/publication gates remain unchanged and open.

## Wave 65 - Milestone 16 editorial TUI polish, Atelier and Paper themes - 21 November 2026

- Feature `062` (`specs/062-editorial-tui-aesthetic-and-atelier-themes/`) added
  curated built-in themes `atelier` (warm obsidian-espresso dark) and `paper`
  (warm archival rag-paper light) across `src/config/schema.rs`, `src/ui/theme.rs`,
  `src/ui/theme/custom.rs`, and `src/diagnostics/doctor.rs`, with all non-border
  tokens verified at `>= 4.5:1` contrast across all 4 surfaces and `>= 11.7:1`
  for primary ink.
- Unified badge hierarchy on `Theme::keycap` (`SurfaceOverlay` elevation on
  `SurfaceAlt` rails) and `Theme::recessed_pill` (non-dimmed `SurfaceAlt` pills
  inside `SurfaceOverlay` modals), and refined editorial chrome across
  `header.rs`, `footer.rs`, `objects.rs`, `editor.rs`, `results.rs`, `palette.rs`,
  and `overlays.rs` (including width-aware `render_capsule_bar`, hairline modal
  dividers, full-width Spotlight palette input bars, and right-aligned wide
  footer hint rails).
- Rendered and visually inspected all 14 2x HiDPI showcase screenshots in
  `docs/assets/screenshots/` (adding `workbench-atelier.png` and
  `workbench-paper.png`, framing `error-diagnostics.png`, and fixing
  `schema-snapshot.png` `[INFO: 1]` right-edge clipping via `render_capsule_bar`).
- Verified locally on macOS arm64 (`rustc 1.100.0`) against live PostgreSQL
  18.7 plain and TLS fixtures: `cargo --locked xtask verify` passed (`2,171`
  tests across `53` suites including `1,710` lib tests; `0` failed; `1`
  Unix-socket integration skip with `IGNATIUS_TEST_PG_SOCKET_URI` unset),
  standalone contract tests passed (`23` doc + `88` release + `4` theme + `16`
  workflow = `131` passed), `actionlint` passed, `diff -u AGENTS.md CLAUDE.md`
  matched byte-for-byte, and sidecar-test/dash checks passed.
- Open Wave 64 human Warp/VoiceOver/NVDA, Windows 11, Linux desktop, and
  ADR-0008 owner signing/provenance/publication gates remain unchanged and open.

## Wave 64 - P3 Warp acceptance, PR 121 and ADR-0008 review - 21 November 2026

- The exact `ci/44721590021-1` (`5e5712a`) `aarch64-apple-darwin` archive
  verified against `release-manifest.json` (`a7321380...`) and ran inside
  installed `/Applications/Warp.app` (`0.2026.11.11.08.17.01`, `116x30`) via
  temporary launch configuration (cleaned up afterward). Direct OSC 11 returned
  `\x1b]11;rgb:0000/1313/1919\x07` (`#001319`, luminance `0.005359` -> `dark`),
  `ignatius doctor --json` (`ui.theme = "auto"`) passed (`11 ok`), live
  `verify-full` PG 18.7 `--plain` journey passed with zero ANSI bytes, and
  full-screen runs (`auto`, `NO_COLOR=1`, `--ascii`, `ui.mouse = false`)
  restored `stty -g` and OSC 11 byte for byte after `SIGTERM`. Under `TERM=dumb`
  on a real Warp TTY, `5e5712a` suppressed color rather than refusing
  full-screen entry (piped `!is_terminal` refused with exit 2); `compatibility.md`
  was reconciled. VoiceOver was inactive (`voiceOverOnOffKey` absent), and human
  Warp, Windows 11, Linux desktop, and screen-reader auditory reviews remain
  open. [Warp acceptance evidence](operations/verification.md#installed-warp-acceptance-pr-121-and-adr-0008---21-november-2026)
- Dependabot PR #121 (`7248fcde20ed88f0470a52534667fb86b5acac54`, `Cargo.lock`-only:
  `bytes 1.12.2`, `clap 4.6.8`, `clap_complete 4.6.12`, `clap_derive 4.6.8`,
  `syn 3.0.10`, `zeroize 1.9.2`) passed all 17 runnable hosted CI/CodeQL checks,
  local `cargo --locked xtask verify` against PG 18.7 plain/TLS (`2,159`
  executed + `1` Unix-socket skip), `127` contract tests, and CycloneDX 1.5 SBOM
  `generate`/`verify` (`328` crates), and squash-merged into `main` as
  `9cc6d7e0d6e7f2cc4d04daa17421d9a5c882a35f` (post-merge CI `44940180107` and
  CodeQL `44940180103` passed).
- Re-checking `ci/44721590021-1` confirmed `cargo --locked xtask release check`
  exits `1` with 8 open ADR-0008 blockers; `008 T033` and `T035` remain open
  with an owner release decision checklist in [release operations](operations/release.md#owner-release-decision-checklist-adr-0008).

## Wave 63 - Release quickstart and cancellation - 20 November 2026

- The full verifier at the retained candidate source `61425c3` passed 2,157
  cases with no skipped gates, including plain, verified TLS and native
  Unix-socket PostgreSQL 18.7. The disposable fixtures were cleaned up.
- The local arm64 packaging quickstart passed its record, checksum and scope
  checks. Independent aggregation from the three hosted target bundles matched
  all 12 retained files. T033 and T035 remain open for hand use, canonical
  evidence and verified release trust.
  [Release quickstart evidence](operations/verification.md#release-quickstart-replay)
- An owned macOS PTY verified that the exact retained archive drew and accepted
  edits during delayed connection and metadata replies. PostgreSQL confirmed
  the cancellation with SQLSTATE `57014`. The archive showed the diagnostic
  and omitted the specified confirmed status.
  [Delayed PostgreSQL evidence](operations/verification.md#delayed-connection-metadata-and-cancellation)
- An optimized build at `53c6ab2` displayed the correct pending and confirmed
  wording for two consecutive PostgreSQL cancellations. The diagnostic and
  recovery query passed. The layout suite verified earlier result labelling
  and visible `ROLLBACK` guidance at 40x8.
  [Cancellation regression](operations/verification.md#delayed-connection-metadata-and-cancellation)

## Wave 62 - Release candidate review - 20 November 2026

- The release review and support matrix now use `61425c3` and the three exact
  `ci/44681770913-1` archives. The record validated as `blocked`. All three
  archive checksums and manifest entries verified independently. The Actions
  aggregate is scheduled to expire on 27 November 2026 at 07:47:52 SAST.
  [Candidate review](operations/release.md#candidate-review---20-november-2026)
- The signature example requires an exact approved workflow identity. The
  provenance examples require the approved signer or builder and source inputs.
  Shell checks exercised the examples with synthetic values and confirmed that
  missing approval inputs stopped before verifier invocation. Verified trust
  sidecars and exact release authorization are open.
- The exact macOS archive measured 1.422 ms editor, palette and completion
  p95 over 120 warmed actions and 15.090 ms grid p95 over 105. Timing ended
  when the owned PTY showed the expected state. Native display timing and
  hand use remain open. [Interaction timings](operations/verification.md#archived-release-interaction-timings)
- Emulated Ubuntu x86-64 with xterm measured 85.964 ms local-action p95 and
  83.660 ms grid p95 with 105 warmed actions each. Both measurements include
  input injection and framebuffer observation. Two server-order restorations
  in the grid run took more than 100 ms.
  [Linux timing method](operations/verification.md#archived-release-interaction-timings)
- Windows 11 ARM64 measured 15.441 ms console-buffer p95 across 120 warmed
  local actions on the emulated x64 archive, including default Ctrl+Space.
  The live TLS query and cursor restoration passed afterward.
  [Native Windows timing run](https://github.com/tkomane/ignatius/actions/runs/44702492388)
- The same Windows archive measured 47.403 ms console-buffer p95 across 105
  warmed grid actions at 90x27 with 1,000 retained rows. One filter application
  took 119.757 ms. The read-only TLS query and PowerShell prompt restoration
  passed again. Windows compositor timing and desktop hand use remain
  open.
  [Windows grid run](https://github.com/tkomane/ignatius/actions/runs/44708743953)
- The repeat measured 47.708 ms console-buffer p95 across 105 actions.
  One authenticated capture after timing showed the filtered grid and both
  CJK glyphs in native Windows Terminal. The live TLS result and PowerShell
  restoration passed again.
  [Windows compositor capture and repeat](https://github.com/tkomane/ignatius/actions/runs/44712917157)

## Wave 61 - Selected archive installation preflight - 20 November 2026

- The release guide now verifies one exact archive against the release-wide
  checksum list and manifest. The revised examples accepted the exact
  `61425c3` archives and refused wrong bytes, targets and duplicate entries.
- The macOS missing-tool probe stopped before extraction. The exact Linux
  archive started with glibc 2.39 and failed before Ignatius started when its
  ELF interpreter was absent.
  [Preflight evidence](operations/verification.md#selected-archive-verification-and-missing-prerequisites)

## Wave 60: Live TLS from release archives - 20 November 2026

- All three exact `61425c3` archives returned a read-only PostgreSQL result
  over `verify-full`, refused the wrong certificate name with exit 6,
  passed the scoped debug privacy check, and removed their disposable fixtures.
  [Live archive evidence](operations/verification.md#live-tls-from-the-packaged-structured-result-build---20-november-2026)
- The same macOS archive rendered the JSONB inspector in a local owned PTY.
  The Linux archive rendered and completed a reviewed JSONB edit in isolated
  xterm, with full precision confirmed on the server. Both restored their
  terminal state after Ctrl+Q.
- A replacement and rollback between the exact `4e9509c` and `61425c3`
  archives passed 22 checks each on macOS arm64 and hosted Linux and
  Windows x64. The restored build retained configuration, saved queries
  and history byte for byte.
  [Replacement evidence](operations/verification.md#same-path-replacement-and-rollback-of-the-structured-result-build)
- Native Windows 11 Terminal with PowerShell 7 displayed a read-only
  PostgreSQL 17.12 query from the same archive over `verify-full`. Ctrl+Q
  restored the cursor, console modes and original prompt. Hand use stays
  open. [Windows 11 evidence](operations/verification.md#native-windows-11-workbench-over-verified-tls)

## Wave 59: Packaged structured results and terminal evidence - 20 November 2026

- The non-publishing rehearsal for `61425c3` passed all 15 jobs. Independent
  readback verified the 12 retained files, three archive and executable
  checksums, and 33 runtime checks. Repeat archives matched byte for byte on
  all three targets. Both Windows repeats used the same runner.
  [Release rehearsal](https://github.com/tkomane/ignatius/actions/runs/44681770913)
- All three CycloneDX inventories bound to the exact archive manifest and
  matched the independently computed SHA-256 of the 41 vendored driver files,
  `a4bcba905d56cd5badd76d2bcc8d5616b7c8a7b3591ae3aa66d407331fa84e94`.
  The readiness check returned blocked for the untagged candidate with
  incomplete canonical evidence, signature and provenance.
  [Inventory procedure](operations/release.md#candidate-dependency-inventories)
- Plain mode T034 now references the completed 24-case native ConPTY
  restoration matrix. The current platform documents link to the Windows 11
  PowerShell workbench and Linux xterm receipts. Terminal and screen-reader
  hand use remain open. [ConPTY evidence](operations/verification.md#native-windows-bracketed-paste-restoration---20-november-2026)

## Wave 58: Structured result column identity - 20 November 2026

- Cell Detail uses the table OID, attribute, type OID and type modifier
  from the original simple-query response when reviewing an edit.
  The later description supplies type details only when the retained column
  names, type OIDs and modifiers agree. Derived values without a table
  attribute remain inspect-only. [Structured cell detail](design/structured-type-inspector.md)
- The new original-text and reviewed-edit checks passed on PostgreSQL 14.25,
  15.20, 16.16, 17.12 and 18.7 from macOS arm64. They exercised a direct
  column with an alias, a derived JSONB value, a guarded edit and lossy
  output settings. [Reviewed fixture digests](../docker/postgres-images.env)
- Live typmod and reviewed-edit checks also passed with PostGIS 3.7.0 on
  PostgreSQL 17.12 and pgvector 0.8.7 on PostgreSQL 18.7.
- The release inventory binds the modified driver library to its source
  tree. Cargo Deny 0.20.2 passed the local workspace policy and the
  crates.io advisory and yank check for the original driver release.
  [Candidate dependency inventories](operations/release.md#candidate-dependency-inventories)
- The full local verifier passed with plain and TLS PostgreSQL 18.7. The
  local Unix socket fixture was unset. PR 111 passed all 17 runnable checks
  before merging as `61425c3`. On that revision, main CI passed all 16
  runnable jobs, including the Unix socket test, and all three CodeQL
  languages passed. The scheduled fixture-drift
  check skipped. [PR 111](https://github.com/tkomane/ignatius/pull/111),
  [CI](https://github.com/tkomane/ignatius/actions/runs/44681718143)
  and [CodeQL](https://github.com/tkomane/ignatius/actions/runs/44681718146).

## Wave 57: Windows 11 PowerShell workbench - 20 November 2026

- Native Windows Terminal and PowerShell 7.6.10 on Windows 11 ARM64 opened
  the exact `4e9509c` candidate archive. Ctrl+R returned one read-only
  PostgreSQL 17.12 row in the full-screen workbench. Ctrl+Q restored the
  main screen, console modes and all 171 calibrated cursor pixels. The same
  PowerShell prompt ran a command, and the owned fixture was removed.
  [Live workbench evidence](operations/verification.md#windows-11-powershell-workbench---20-november-2026)
- The x64 renderer control kept its byte-identical restored frame.
  Windows 11 human hand use remains open.
  [x64 control](https://github.com/tkomane/ignatius/actions/runs/44674777493)

## Wave 56: Structured array input - 20 November 2026

- Cell Detail accepts whitespace around PostgreSQL array elements and dimension
  markers. Quoted and escaped whitespace remains in the element, and an
  element edit preserves the source bytes outside that element.
  [Structured cell detail](design/structured-type-inspector.md)
- The reviewed whole-array edit passed on the disposable PostgreSQL 14.25,
  15.20, 16.16, 17.12 and 18.7 fixtures on macOS arm64. The check confirms
  the lower bound, quoted whitespace, SQL NULL, text `"NULL"` and interior
  whitespace after the update.
- `cargo --locked xtask verify` passed on macOS arm64 with PostgreSQL 18.7
  plain and TLS. The local Unix-socket fixture was unset.

## Wave 55: Windows 11 cursor and archive replacement - 20 November 2026

- A native Windows 11 ARM64 Terminal resolved all six shown and hidden
  cursor controls. The archived x64 client hid the calibrated cursor, then
  restored all 171 pixels and the original main-screen crop after Ctrl+Q.
  [Cursor evidence](operations/verification.md#calibrated-windows-11-arm64-cursor-restoration---20-november-2026)
- Two distinct archived builds of version `0.1.0` passed same-path
  replacement and rollback on macOS arm64, Linux x64 and Windows x64.
  Each platform passed 22 checks and preserved configuration, saved queries
  and history. The release quickstart records the remaining hand-use and
  trust gates.
  [Archive replacement evidence](operations/verification.md#same-path-archive-replacement-and-rollback---20-november-2026)

## Wave 54: Native Windows paste restoration - 20 November 2026

- All 24 actual Guard cases restored native bracketed paste across normal,
  error and uncaught-panic paths. Independent readback verified all 72
  clipboard-free state responses and 72 captured crops. T055a is complete
  for Windows Terminal and ConPTY automation.
  [Native paste evidence](operations/verification.md#native-windows-bracketed-paste-restoration---20-november-2026)

## Wave 53: Main packaging rehearsal - 20 November 2026

- The exact main source `bde6711` includes the plan-history lock fix.
  All 15 rehearsal jobs passed across the three supported archive targets.
  Independent readback verified all 12 retained files and 33 runtime checks.
  All repeat comparisons passed, including both clean Windows builds on
  the same runner.
  [Packaging evidence](operations/verification.md#main-packaging-rehearsal---20-november-2026)

## Wave 52: Archived client in Windows 11 ARM64 - 20 November 2026

- A native Windows 11 ARM64 Terminal rendered the retained x64 client under
  emulation. Ctrl+Q exited 0 and restored the console masks and byte-identical
  main-screen crop. The window-specific capture worked while the owned window
  was unfocused. Cursor visibility on ARM64 and Windows 11 hand use with
  PowerShell 7 remain open.
  [Windows 11 evidence](operations/verification.md#windows-11-arm64-archive-rendering---20-november-2026)

## Wave 51: Native Windows Terminal Guard matrix - 20 November 2026

- The actual non-test library Guard passed 24 normal, error and uncaught-panic
  cases on Windows Server 2025 x64 in portable Windows Terminal 1.25.3131.0.
  All eight option combinations were exercised per exit path. The original
  input/output masks, cursor and main-screen sentinel returned. Independent
  checks verified 72 captured crops and the ordered panic markers.
  [Native Guard matrix](operations/verification.md#native-windows-terminal-guard-matrix---20-november-2026)
- W07-064 is complete for this observed automation. Bracketed paste, full
  T055a and Windows 11 hand use remain open.

## Wave 50: Archived Windows client rendering - 20 November 2026

- The retained x64 binary from `ci/44631543576-1` rendered and exited cleanly
  on two Windows Server 2025 x64 runner images in Windows Terminal 1.25.3131.0.
  Both returned the original native console modes and a byte-identical
  main-screen marker and cursor crop after Ctrl+Q.
  [Packaged renderer evidence](operations/verification.md#packaged-windows-terminal-startup-and-quit---20-november-2026)
- The Windows 11 ARM64 desktop denied foreground activation of the owned
  Terminal window before Ignatius launch.
  [Windows 11 attempt](https://github.com/tkomane/ignatius/actions/runs/44653416231)

## Wave 49: Terminal and packaged runtime verification - 20 November 2026

- The open-source Warp Integration renderer ran the exact archived Ignatius
  binary on hosted Apple silicon. Native captures show alternate-screen
  startup and the shell after Ctrl+Q. The original terminal modes returned,
  the client exited zero and OSC 11 returned the same colour before and after.
  [Warp source renderer run 44642684577](https://github.com/tkomane/ignatius/actions/runs/44642684577)
- [Warp startup run 44641238666](https://github.com/tkomane/ignatius/actions/runs/44641238666)
  reached the Terms of Service notice in the signed arm64 app on a hosted
  macOS desktop. Ignatius never started in this run. Stock Warp visual
  acceptance remains open.
- [Windows Terminal renderer run 44632416860](https://github.com/tkomane/ignatius/actions/runs/44632416860)
  passed all six synthetic cursor controls in stock portable Windows Terminal
  1.25.3131.0 on Windows Server 2025 x64. The main-screen sentinel returned,
  the original console modes were restored and the owned processes exited
  zero. Independent pixel readback confirmed all six captures. The Ignatius
  `TerminalGuard` matrix and Windows 11 hand use remain open.
- [Main-dispatched rehearsal 44631543576](https://github.com/tkomane/ignatius/actions/runs/44631543576)
  at candidate source `cec95f6` passed all 15 jobs. Each extracted archive
  passed eleven runtime checks, including malformed configuration refusal,
  byte-preserved history after rollback and the debug privacy check on a
  refused `--plain` connection. All 12 aggregate files were independently
  verified. [Runtime evidence](operations/verification.md#packaged-runtime-rehearsal---20-november-2026)
- [Live archive run 44634774028](https://github.com/tkomane/ignatius/actions/runs/44634774028)
  passed verified TLS, read-only mode, hostname refusal and debug privacy
  against PostgreSQL 17.11 using the exact Windows archive from that rehearsal.
- [PR 101](https://github.com/tkomane/ignatius/pull/101) fixed a false
  plan-history lock contention error reproduced on macOS during concurrent
  process launches. The guard releases the lock before closing its file.
  The regression still rejects a second writer while the guard is held.

## Wave 48: Per-target release inventories - 20 November 2026

- [Rehearsal 44623448688](https://github.com/tkomane/ignatius/actions/runs/44623448688)
  at `739b1c4` retained three CycloneDX inventories, one for each archive.
  An independent download verified the 12-file scope, the three official
  schema checks and the archive and executable checksums. All 27 hosted
  runtime checks passed. [Inventory evidence](operations/verification.md#release-inventory-rehearsal---20-november-2026)
- The rehearsal's Windows repeat archives differed. The jobs used image
  revisions `20261103.298.1` and `20261116.315.1`, which supplied different
  compiler, linker and librarian hashes under the same version labels.
  Windows repeats now share a disposable VM with clean build outputs and
  checked native inputs. Reproducibility across separate Windows images
  remains open.
- [Rehearsal 44627234677](https://github.com/tkomane/ignatius/actions/runs/44627234677)
  at `d4642d0` passed all 15 jobs. The two clean Windows builds on the same VM
  produced identical ZIPs. The independent macOS and Linux repeat builds
  matched byte for byte on each target. A separate download reverified all
  three inventories and their exact archive and executable checksums.
- A local run of the weekly PostgreSQL fixture comparison found that the
  public Alpine tags for all five supported majors still match the reviewed
  digests on 20 November 2026.
- The exact Linux archive from `44627234677` opened PostgreSQL 18.7 over a
  Unix socket in isolated xterm, executed a read-only JSONB query and
  restored the main-screen pixels and terminal modes after resizing and
  quitting. [Linux renderer evidence](operations/verification.md#linux-xterm-renderer-and-restoration---19-november-2026)

## Wave 47: Windows live archive verification - 19 November 2026

- [Windows archive run 44617258680](https://github.com/tkomane/ignatius/actions/runs/44617258680)
  verified the retained `4cdfa5c` Windows ZIP from build `ci/44605153852-1`.
  The extracted client queried PostgreSQL 17.11 in a read-only `verify-full`
  session on Windows Server 2025 x64. It rejected the numeric hostname with
  TLS exit 6, passed the scoped debug privacy check, and the job confirmed
  fixture cleanup. [Exact archive evidence](operations/verification.md#exact-archive-runtime-checks---19-november-2026)
- The diagnostic is a manual workflow with read-only permissions. It verifies
  the exact candidate aggregate before extracting and executing the Windows
  binary. Windows Terminal hand use and release readiness remain open.

## Wave 46: Linux renderer and release trust preflight - 19 November 2026

- The exact Linux archive from rehearsal `44605153852` passed a live
  verified-TLS query, structured JSONB inspection, resize and Ctrl+Q in an
  isolated Ubuntu xterm display. Native terminal mode reports and framebuffer
  checks distinguish fixed-size restoration from xterm's resize gravity.
  [Renderer evidence](operations/verification.md#linux-xterm-renderer-and-restoration---19-november-2026)
- The downloaded macOS and Linux archives from the same exact rehearsal
  passed a PostgreSQL 18.7 `verify-full` query and rejected a mismatched
  hostname. A synthetic SQL marker stayed out of debug outputs and local
  state. The Windows archive has the hosted install and rollback receipt.
  [Archive runtime evidence](operations/verification.md#exact-archive-runtime-checks---19-november-2026)
- The release trust preflight accepts SLSA v1 statements in bare in-toto,
  standalone DSSE and supported Sigstore bundle formats. It now requires
  the same provenance subject to bind the exact manifest archive name and
  SHA-256. Cryptographic verification, independently verified candidate
  provenance and signatures, and release-owner authorization remain open.
  [Release trust checks](operations/release.md#trust-bundle-sidecar-verification)

## Wave 45: Playground onboarding and terminal evidence - 19 November 2026

- The merged packaging fix is `4cdfa5c`. Its exact push checks are
  [CI 44605084297](https://github.com/tkomane/ignatius/actions/runs/44605084297)
  and [CodeQL 44605084165](https://github.com/tkomane/ignatius/actions/runs/44605084165).
  The immutable-source non-publishing rehearsal is
  [44605153852](https://github.com/tkomane/ignatius/actions/runs/44605153852).
- The README now uses the credential from `docker/dev.env`, the playground CA
  for verified TLS, and a query that returns three rows on the fresh PostgreSQL
  18.7 fixture. Both connection examples and the query ran locally. The
  documentation contract validates the pasted profile config.
- A clean local arm64 build at `4cdfa5c` exited 0 on SIGTERM from a native
  Warp `v0.2026.11.11.08.17.stable_01` session on macOS 27.2.1. The wrapper
  verified identical POSIX terminal settings before launch and after exit.
  Native cursor appearance, OSC 11 response and visual hand use remain open.
- The same clean build ran in a separate owned macOS PTY against PostgreSQL
  18.7 with `verify-full`. Three rows returned, JSONB Cell Detail opened,
  and a live resize from 116x30 to 30x6 and back preserved the result. Ctrl+Q
  restored the POSIX modes and emitted cursor, mouse, paste and alternate
  screen restoration. The PTY supplied a synthetic OSC 11 reply.
- The two existing 100-action release-mode latency contracts at the
  tree-identical `ce0ee8d` verification head measured p95 of 0.223 ms for
  input/palette/completion and 0.388 ms for the 1,000-row grid on macOS arm64.
  These measurements cover the synthetic reducer and renderer actions.

## Wave 44: Hosted Milestone 15 and Windows packaging - 19 November 2026

- [PR 94](https://github.com/tkomane/ignatius/pull/94) merged Milestone 15
  to `33487f0` after 17 runnable hosted checks passed. This includes Rust
  1.90, Linux, macOS, Windows, CodeQL, PostgreSQL 14 and 18, and the
  PostgreSQL 18 Unix-socket job. The exact merge runs are
  [CI 44602705603](https://github.com/tkomane/ignatius/actions/runs/44602705603)
  and [CodeQL 44602705618](https://github.com/tkomane/ignatius/actions/runs/44602705618).
- [PR 93](https://github.com/tkomane/ignatius/pull/93) pins MSVC 14.44.35207
  and Windows SDK 10.0.26100.0 for Windows candidate and repeat builds.
  [Rehearsal 44601135904](https://github.com/tkomane/ignatius/actions/runs/44601135904)
  at `353431a` passed all 16 jobs. The three Windows builds recorded matching
  tool hashes on one runner image. The Linux, macOS and Windows repeat
  archives matched byte for byte, and installation and rollback passed on
  all three. The downloaded aggregate verified all three checksums.
- Native terminal acceptance and the signature, provenance and owner
  authorization gates in [ADR-0008](architecture/decisions/0008-packaging-and-release.md)
  remain open.

## Wave 43: Milestone 15 and readiness checks - 19 November 2026

- [PR 92](https://github.com/tkomane/ignatius/pull/92) refreshed the README
  with 12 reproducible synthetic Ratatui captures, including both new themes
  and the three M14 overlays. The companion HTML guide passed headless
  Chrome layout, keyboard focus, console and image checks at 320, 390, 820
  and 1440 px.
- [059](../specs/059-structured-type-and-jsonb-inspector/spec.md) adds a
  bounded tree and reviewed edits to Cell Detail.
  [060](../specs/060-query-plan-history-and-regression-timeline/spec.md)
  records local query-plan observations and measurements.
  [061](../specs/061-multi-target-environment-diff-and-fleet-health/spec.md)
  compares read-only catalog and health evidence across named profiles.
- The integrated `cargo --locked xtask verify` passed at `10b76d9` on
  macOS arm64 with PostgreSQL 18.7 plain and TLS. Live contracts also covered
  PostGIS 3.6.4 on 17.11 (geometry, geography and a whole-geometry update)
  and pgvector 0.8.2 on 18.4 (dense vector inspection and a coordinate
  update). Half and sparse vectors have parser evidence. The local Unix
  socket case skipped because its fixture URI was unset.
- Five focused M15 live contracts per major passed on the local reviewed
  PostgreSQL 14.25, 15.20, 16.16 and 17.12 plain fixtures. They covered
  three structured-edit routes, the index revision timeline, and fleet
  equality and partial results. The manifest digests are in
  [the fixture map](../docker/postgres-images.env).
- [Windows ConPTY diagnostic 44595685632](https://github.com/tkomane/ignatius/actions/runs/44595685632)
  at `28dcc4b` passed no-guard, known-unrestored and hung-child controls.
  Native setters and main-screen VT cursor visibility were observable.
  The retained transport emitted cursor hide and show before leaving the
  alternate screen.
  Alternate-screen VT visibility remained unobservable, and the strict
  capability check failed. Windows Terminal, Linux full-screen and Warp
  hand-use acceptance remain open.
- [Candidate rehearsal 44595130441](https://github.com/tkomane/ignatius/actions/runs/44595130441)
  archived and smoke-tested Linux, macOS and Windows at `28dcc4b`. The
  retrieved aggregate passed all three checksum checks. Linux and macOS
  repeat builds matched. Windows used different MSVC linker versions
  (14.52 and 14.51) and failed byte equality. The candidate remains
  non-publishable under ADR-0008.

## Wave 42: Post-merge baseline and local fixtures - 19 November 2026

- On `main` at `28dcc4b927b04d5822b1392f902b6d37ebc90aa6`,
  [CI run 44592484401](https://github.com/tkomane/ignatius/actions/runs/44592484401)
  passed all 16 runnable jobs. This includes Rust 1.90, Linux, macOS, Windows,
  the PostgreSQL 14-18 matrix and the PostgreSQL 18 Unix-socket job. The
  scheduled fixture-drift job was skipped on this push.
- [CodeQL run 44592484219](https://github.com/tkomane/ignatius/actions/runs/44592484219)
  passed its Actions, Python and Rust jobs on the same commit.
- The local plain and TLS Compose defaults now use PostgreSQL 18.7, matching
  the server patch version in the reviewed PostgreSQL 18 digest. Explicit
  `IGNATIUS_POSTGRES_IMAGE` and `IGNATIUS_PG_VERSION` overrides still work.
- The official Docker Hub `14-alpine` through `18-alpine` manifests matched
  the reviewed digest map on 19 November 2026. Both default fixtures reported
  18.7 with three synthetic orders and the expected plain/TLS transport.
- `cargo --offline --locked xtask verify` passed formatting, lints, API docs,
  workspace and doc tests on macOS arm64 with those two live fixtures. The
  local Unix-socket integration skipped because `IGNATIUS_TEST_PG_SOCKET_URI`
  was unset. `actionlint` passed.

## Wave 41 (056-058, Milestone 14: Benchmarks, Snapshots & Runbooks, Material 3 Theme & CI Fixes) Delivery - 19 November 2026

Branch `feat/m14-bench-snapshot-runbook-polish` (stacked on Wave 40 `0346210`) delivers Milestone 14 (`056-058`), built-in Google Material Design 3 Tonal Dark theming and TUI/CLI polish, and DevOps CI fixes:

- **DevOps CI & Secret-Scan Fixes**:
  - Refreshed PostgreSQL fixture digests in `docker/postgres-images.env` (`2026-11-19`) for PostgreSQL 14.25, 15.20, 16.16, 17.12, and 18.7 on Alpine 3.24 (`workflow_contract` 15/15 passing; `docker/compose.yaml` default fallback remains `18.6` when `IGNATIUS_POSTGRES_IMAGE` is unset).
  - Added a narrowly scoped `[[allowlists]]` entry in `.gitleaks.toml` for the synthetic `tok_live_abc123xyz` test token in `src/cluster/tests.rs` (matching the `179e0f3` precedent).
  - Noted open Dependabot PRs `#87` and `#88` without altering `Cargo.toml` or `Cargo.lock`.
- **Google Material Design 3 Tonal Dark Theme & Quiet-Precision Polish**:
  - Added built-in `ThemeChoice::Material` (`"material"`) and `ThemeSelection::Material` across `src/config/schema.rs`, `src/ui/theme.rs`, `src/ui/theme/custom.rs`, and `docs/design/theme-tokens.md`, including `SwitchTheme` cycle ordering and WCAG contrast verification across all 4 surface tiers (`#111318`, `#191C22`, `#22262E`, `#2B303A`).
  - Refined `src/ui/widgets/footer.rs` (`Theme::pill(Token::Focus)` hints with ASCII/Unicode delimiters), `src/ui/widgets/header.rs` (group separator between connection posture and telemetry), `src/ui/widgets/results.rs` and `src/ui/widgets/objects.rs` (structured empty-state typography and starter key pills), and `src/diagnostics/doctor.rs` (aligned `STATUS  CHECK  DETAIL` layout and resolved theme reporting).
- **Feature `056-query-benchmarks-and-regression-suite`**:
  - Pure statistics and A/B comparison engine in `src/bench/mod.rs` (`DEFAULT_WARMUP_RUNS = 2`, `MAX_WARMUP_RUNS = 20`, `DEFAULT_MEASURED_RUNS = 10`, `MAX_MEASURED_RUNS = 200`, `BENCH_SPARKLINE_BUCKETS = 12`, Welford mean/stddev, linear-interpolated `p50`/`p95`/`p99`, QPS, 12-bucket ASCII/Unicode sparklines, plain-ASCII `table`/`plain`/`json` renderers) paired with rollback-safe `BEGIN`/`ROLLBACK` runner in `src/postgres/bench.rs` and `Session::run_benchmark`.
  - Interactive TUI overlay (`Ctrl+K '` / `query-bench`) and scriptable `ignatius bench` CLI subcommand (`tests/bench_contract.rs`).
- **Feature `057-schema-snapshots-and-drift-guard`**:
  - Pure canonical snapshot model, SHA-256 fingerprint finalizer, and `Breaking`/`Warning`/`Info` drift diff engine in `src/snapshot/mod.rs` (`MAX_SNAPSHOT_TABLES = 500`, `MAX_SNAPSHOT_COLUMNS = 5000`, `MAX_SNAPSHOT_INDEXES = 2000`, `MAX_SNAPSHOT_POLICIES = 1000`, `DriftFailThreshold`, plain-ASCII `table`/`plain`/`json` renderers) paired with zero-row-read PG 14-18 `pg_catalog` extractor in `src/postgres/snapshot.rs` and `Session::capture_schema_snapshot`.
  - Interactive TUI overlay (`Ctrl+K "` / `schema-snapshot`) and scriptable `ignatius snapshot capture|check` CLI subcommands (`tests/snapshot_contract.rs`).
- **Feature `058-interactive-sql-notebook-runner`**:
  - Pure Markdown and `-- @cell` buffer parser, `classify_all` write-guard dry-run planner, and plain-ASCII `table`/`plain`/`json`/`markdown` report renderer in `src/runbook/mod.rs` (`MAX_RUNBOOK_CELLS = 200`, `MAX_RUNBOOK_BYTES = 1048576`, `-- @name:`, `-- @readonly`, `-- @expect-rows:` directives).
  - Local TUI overlay (`Ctrl+K ?` / `sql-runbook`) with cell jump and write-guard toggle, plus scriptable `ignatius runbook` CLI subcommand (`tests/runbook_contract.rs`).
- **Docs & Interactive Guide**:
  - Reconciled `README.md`, `docs/design/keymap.md`, `docs/design/theme-tokens.md`, `docs/product/roadmap.md`, `CHANGELOG.md`, and the external HTML interactive guide (`node --check` passed on both `<script>` blocks).
- **Verification**:
  - `cargo xtask verify` exited `0` (on macOS arm64 with Homebrew `rustc 1.100.0`) against live plain (`127.0.0.1:55432`) and TLS (`localhost:55433`) PostgreSQL `18.7` containers started via `IGNATIUS_POSTGRES_IMAGE="$(./docker/postgres-image.sh 18)"` (`docker.io/library/postgres@sha256:ff64c9e3bdf8e2120107d3559de8db314e8305f7e38c5105903c6295876738ff`, `SELECT version()`: `PostgreSQL 18.7 on aarch64-unknown-linux-musl, compiled by gcc (Alpine 15.2.0) 15.2.0, 64-bit`): formatting, `clippy --locked --workspace --all-targets --all-features -- -D warnings`, `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps`, 1675 lib unit tests, 11 xtask unit tests, 22 `documentation_matches_the_build`, 15 `workflow_contract`, 80 `cli_contract`, 4 `theme_contract`, 66 `postgres_integration`, 4 `cloud_identity_integration`, 8 `terminal_restore`, `bench_contract` (1), `snapshot_contract` (1), `runbook_contract` (1), and all remaining workspace suites (2107 executed test cases passing across 51 test binaries; 0 doc tests) passed. Unix-socket integration (`tests/postgres_socket_integration.rs`, 1 test) skipped (`IGNATIUS_TEST_PG_SOCKET_URI` unset).
  - Local `actionlint` passed (exit 0); pinned Gitleaks (`ghcr.io/gitleaks/gitleaks:v8.30.0@sha256:691af3c7c5a48b16f187ce3446d5f194838f91238f27270ed36eef6359a574d9`) passed on full Git history (286 commits, 12.42 MB, 0 leaks) and source directories (`src`, `tests`, `docs`, `specs`, `xtask`, `.github`, 0 leaks; gitignored `docker/tls/generated/*.key` throwaway keys excluded). Direct Rust 1.90 MSRV compilation remains unverified locally (`rustc 1.100.0` installed, no `rustup`; static audit found no post-1.90 stdlib APIs).

## Wave 40 (053-055, Milestone 13: Live Data CRUD, Plan Diff & Analytics) Delivery - 18 November 2026

Branch `feat/m13-crud-plandiff-analytics` (stacked on Wave 39 `c08230d`) delivers Milestone 13 (`053-055`):

- **Feature `053-live-data-browser-and-batch-crud`**:
  - Pure keyset-paginated query synthesis and batch transactional CRUD SQL generator in `src/crud/mod.rs`, paired with async `inspect_table_columns_and_pk` and `browse_table_page` in `src/postgres/crud.rs` (`DEFAULT_PAGE_SIZE = 50`, `MAX_PAGE_SIZE = 500`, `MAX_BATCH_MUTATIONS = 200`, `ctid` fallback, strict filter validation, and refusal of keyless/partial-PK `UPDATE`/`DELETE`).
  - Field Industrial TUI overlay (`Ctrl+K _` / `data-browser`) with tuple cursor navigation (`n`/`p`/`s`/`Enter`/`g`/`d`) and scriptable `ignatius browse` CLI subcommand (`table`, `plain`, `json`, `-o`, `--force`).
- **Feature `054-explain-buffers-wal-and-plan-diff`**:
  - Rollback-safe extended `EXPLAIN` runner in `src/postgres/plandiff.rs` (`EXPLAIN (FORMAT JSON, VERBOSE, SETTINGS)` in estimate mode; `BEGIN; EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS, FORMAT JSON); ROLLBACK;` in analyze mode) and leaf-accurate plan parser + A/B diff engine in `src/plandiff/mod.rs`.
  - Field Industrial 3-tab TUI overlay (`Ctrl+K /` / `plan-diff`) supporting two-statement automatic Baseline/Candidate capture and `[m]` Analyze toggle, plus scriptable `ignatius plan-diff` CLI subcommand.
- **Feature `055-result-analytics-and-rich-exports`**:
  - Zero-dependency pure-Rust column profiler (`Welford` mean/stddev, `p50`/`p95`, 8-bucket histograms, ASCII/Unicode sparklines, top values), standalone XSS-escaped Field Industrial HTML5 report generator (`render_html_report`), and streaming Apache Parquet binary writer (`write_parquet` via internal `TCompactProtocol` + RLE framing) in `src/analytics/mod.rs`.
  - Interactive TUI overlay (`Ctrl+K $` / `result-analytics`), expanded `Ctrl+K e` export formats (`ExportFormat::Html`, `ExportFormat::Parquet`), and scriptable `ignatius analytics` CLI subcommand.
- **Verification**:
  - `cargo xtask verify` exited `0` against live plain (`127.0.0.1:55432`) and TLS (`localhost:55433`) `postgres:18.6-alpine` containers: formatting, `clippy --all-targets -- -D warnings`, API documentation, 1632 lib unit tests, `documentation_matches_the_build`, and all integration contracts (including `crud_contract`, `plandiff_contract`, and `analytics_contract`) passed. Unix-socket integration skipped (`IGNATIUS_TEST_PG_SOCKET_URI` unset).

## Wave 39 (050-052, Milestone 12: Complete psql & Cluster/Replication Parity) Delivery - 18 November 2026

Branch `feat/m12-psql-and-cluster-parity` delivers Milestone 12 (`050-052`) on top of Wave 38 (`b95a089`):

- **Feature `050-psql-metacommands-and-watch-mode`**:
  - Pure `src/metacommand/mod.rs` lexer & SQL translator supporting `\d`, `\d+`, `\dt`, `\dt+`, `\dv`, `\dm`, `\di`, `\ds`, `\dn`, `\du`, `\dg`, `\df`, `\dx`, `\l`, `\l+`, `\conninfo`, `\x [on|off]`, `\timing [on|off]`, `\watch [N]`, `\watch stop|off`, `\?`, and `\h` with safe `LIKE ... ESCAPE '!'` pattern quoting and explicit `Usage` refusal of shell escapes (`\!`) and unsupported file commands (`\i`, `\copy`, `\set`).
  - Interactive TUI dispatch in `src/app/update.rs`, header `[WATCH: Ns #k]` pill & `TimingDisplay` telemetry in `src/ui/widgets/header.rs`, `Ctrl+K :` (`stop-watch`) abort chord, and deadline-driven `WatchTick` scheduling in `src/cli/interactive.rs` (`MAX_WATCH_INTERVAL_SECS = 3600`, `MAX_WATCH_ITERATIONS = 1000`), stopping automatically on `StopWatch`, `Cancel`, `Dismiss`, execution error/cancellation, or connection loss.
  - Headless CLI `ignatius query -c` metacommand execution for catalog queries and `\?`, with explicit exit-code 2 refusal for TUI-only `\x`/`\timing`/`\watch` and shell escapes.
- **Feature `051-logical-replication-and-slot-manager`**:
  - Bounded `src/replication/mod.rs` model and PG 14-18 extractor (`src/postgres/replication.rs`) covering publications, subscriptions (`redact_conninfo` stripping keyword/URI credentials), and replication slots with WAL-retention risk thresholds (`warning` >= 100 MiB or inactive/unreserved, `critical` >= 1 GiB or `lost`) and SQLSTATE `42501` privilege fallback.
  - Field Industrial 3-tab TUI overlay (`Ctrl+K #` / `logical-replication`) with `Enter`/`g` reviewed DDL loading and scriptable `ignatius replication` CLI subcommand (`table`, `plain`, `json`, `--section`, `-o`, `--force`).
- **Feature `052-server-config-hba-and-infra-catalog`**:
  - Bounded `src/cluster/mod.rs` model and PG 14-18 extractor (`src/postgres/cluster.rs`) covering `pg_settings`, `pg_hba_file_rules` (`HbaRisk` classification and `42501`/`42P01` fallback), `pg_available_extensions`, `pg_tablespace`, and FDWs/foreign servers with secret option masking (`mask_options`) and reviewed DDL generation.
  - Field Industrial 5-tab TUI overlay (`Ctrl+K @` / `cluster-config`) with `m` modified-only filtering and scriptable `ignatius cluster` CLI subcommand (`--section`, `--modified-only`, `--filter`, `table`, `plain`, `json`, `-o`, `--force`).
- **Verification**:
  - `cargo xtask verify` exited `0` against live plain (`127.0.0.1:55432`) and TLS (`localhost:55433`) `postgres:18.6-alpine` containers: formatting, `clippy --all-targets -- -D warnings`, API documentation, 1593 lib unit tests, 22 `documentation_matches_the_build` tests, and all integration contracts (including `metacommand_contract`, `replication_contract`, and `cluster_contract`) passed. Unix-socket integration skipped (`IGNATIUS_TEST_PG_SOCKET_URI` unset).

## Wave 38 (Field Industrial Theme, M9/M10 TUI Polish & Documentation Reconciliation) Delivery - 18 November 2026

Branch `feat/field-industrial-polish-and-docs` delivers built-in `field-industrial`
theming, Field Industrial visual consistency across M9/M10 widgets, and full
documentation alignment ahead of Milestone 12:

- **Built-in `field-industrial` Theme (`ThemeChoice::FieldIndustrial`)**:
  - Matte anodized slate surfaces (`#16181E`, `#1C1F27`, `#232732`, `#2A2F3D`),
    warm bone typography (`#F4F3EF`), signal orange focus (`#FF6A00`), phosphor
    amber warnings (`#FBBF24`), alpine sage success (`#24C992`), and graphite
    borders (`#3E465B`).
  - Verified in `src/ui/theme/tests.rs` against WCAG contrast matrices across
    all 4 surfaces and all 4 color depths; included in `SwitchTheme` cycle and
    `[theme] extends = "field-industrial"`.
- **M9/M10 Field Industrial TUI Polish**:
  - `render_lint_findings`: icon header, semantic `[FINDINGS: N] [ERRORS: E] [WARNINGS: W]`
    capsules, full-width `Token::Selection` highlight bar across all color depths,
    bracketed `[Enter]`/`[r]`/`[j/k]`/`[Esc]` hints, truncation-safe scrolling,
    and `j`/`k`/`R`/`PageUp`/`PageDown` key bindings in `src/app/update.rs`.
  - `render_snippet_library`: ASCII-aware preview rules & line-number gutters, plus
    full-width selection bar in the snippet list pane.
  - `render_recovery_capsule`, `render_tab_bar`, & split panes: `theme.capsule(Token::Warning)`
    pill contrast for unsaved crash recovery, 16-tab windowing around the active tab
    with `<`/`>` overflow markers, and secondary split buffer badges even when non-empty.
- **Documentation & Guide Reconciliation**:
  - Reconciled `README.md`, `docs/design/theme-tokens.md`, `docs/design/keymap.md`,
    `docs/architecture/pgadmin-parity-plan.md`, `docs/product/roadmap.md`
    (marking M11 complete and scheduling M12 `050-052` + M13 `053-055`), and the
    interactive HTML guide.
  - Authoritative `cargo xtask verify` passed completely against live plain and
    TLS `postgres:18.6-alpine` containers (1559 lib unit tests, all integration
    contracts and 22 documentation matches passing; Unix-socket gate skipped
    without `IGNATIUS_TEST_PG_SOCKET_URI`).

## Wave 37 (047-049, Milestone 11) Delivery - 12 November 2026

Resume on branch `feat/m11-operational-data`. Milestone 11 (Operational Data
Lifecycle) is implemented and verified in this working tree:

- **Feature `047-restore-drills`**:
  - `ignatius restore-drill <target> --backup PATH` reads the archive table of
    contents with `pg_restore --list`, creates `<source>_ignatius_drill_<UTC>`
    from `TEMPLATE template0`, restores with `--exit-on-error`, compares user
    relation counts with the source, and measures the restored database.
  - The source database is never the restore target. The scratch name is
    checked against the 63-byte identifier limit, the source name and
    `postgres`/`template0`/`template1`; an existing name and a missing
    `CREATEDB` privilege are refused before any change.
  - A passed drill drops the scratch unless `--keep`; a failed drill keeps it
    for inspection unless `--drop-on-failure`; `--keep` wins. A production
    target requires `--allow-production`, and `--dry-run` inspects the archive
    and prints every step with `PGPASSWORD=[redacted]` without changing the
    server.
  - Exit 0 passed, 1 ran and failed, 2 refused before changes. The report is
    table or JSON and carries archive format, TOC entries, relation counts,
    restored size, duration and a bounded failure reason.
  - `docs/design/restore-drills.md` is compared with the build for formats,
    flags and exit codes.
- **Feature `048-partition-lifecycle`**:
  - `ignatius partition status` reports range, list and hash parents with
    strategy, key, child bounds, sizes, row estimates and default partitions,
    bounded to 500 parents and 5000 partitions.
  - `ignatius partition plan --table billing.invoices --period monthly
    --start 2026-12-01 --count 3` emits reviewed `CREATE TABLE ... PARTITION
    OF` DDL for aligned daily, weekly, monthly and yearly intervals and refuses
    overlaps, unsupported key shapes and unparsable bounds.
  - `--expire-before` appends reviewed detach and drop statements only for
    partitions wholly before the cutoff; `MAXVALUE` and default partitions are
    never expired.
  - There is deliberately no apply command: the reviewed file is applied
    through the migration ledger so one audit path records schema change.
  - The live contract caught two real bugs: overlap detection ignored the lower
    endpoint when the upper bound was `MAXVALUE`, and the PostgreSQL `+00`
    offset needed chrono's `%#z` format.
- **Feature `049-retention-and-growth-audit`**:
  - `ignatius growth` is read-only and works from catalog statistics, bounded
    to 200 relations and 200 sequences.
  - It reports table and index growth, sequence usage, vacuum debt and
    partition candidates, with stable findings: `sequence-exhaustion`
    (critical), `vacuum-debt` and `partitioning-candidate` (warning).
  - A missing statistics window on a fresh database is reported as
    `unavailable` rather than as zero growth.
  - `docs/design/growth-audit.md` is compared with the build in both
    directions.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked --lib growth::` | 17 passed |
| `cargo test --locked --lib partition::` | 15 passed |
| `cargo test --locked --lib drill::` | 12 passed |
| `cargo test --locked --test growth_contract` | 3 passed against live PostgreSQL |
| `cargo test --locked --test partition_contract` | 4 passed against live PostgreSQL |
| `cargo test --locked --test drill_contract` | 4 passed against live PostgreSQL |
| `cargo test --locked --test documentation_matches_the_build` | 22 passed |
| `cargo xtask verify` | Pass, 1975 tests, one semantic skip |

The authoritative `cargo xtask verify` exited successfully against the
disposable `postgres:18.6-alpine` plain and TLS fixtures on ports 55432 and
55433. Formatting, lints, API documentation, 1551 library tests, every
integration suite and 22 documentation matches passed across 42 suites, 1975
tests in total. The PostgreSQL 18 Unix-socket gate remained a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` was not set; that skip is not live socket
evidence. The run used the configured external build cache at
`/Volumes/UtilityBuildCache/Storage/Build/cargo` with no override and
Rust/Cargo 1.99.1. The disposable services were torn down with
`cargo xtask db down` after the run, and `cargo xtask db status` reported
`Not running.`

Live drill evidence covers passing custom and tar archives that drop scratch,
`--keep` that leaves a queryable scratch, a damaged directory archive that
fails and keeps scratch, `--drop-on-failure` retry, dry-run creating nothing,
and refusal of plain SQL, system and source scratch names. Live partition
evidence covers a seeded range, list and timestamptz fixture, an unchanged
catalog after a plan, overlap refusal, unsupported strategy refusal and
argument refusal. Live growth evidence covers sequence exhaustion, vacuum debt,
partition candidates, an empty schema and a fresh database without a
statistics window.

Milestone 11 is complete in source. Native hand use, screen-reader use and
release evidence remain separate from this source delivery.

## Wave 36 (044-046, Milestone 10) Delivery - 12 November 2026

Resume on branch `feat/m10-developer-workflow`. Milestone 10 (Developer
Workflow & CI Automation) is implemented and verified in this working tree:

- **Feature `044-sql-linter-and-safety-analyzer`**:
  - Pure `src/lint/` engine with 13 rules, stable codes and severities,
    protected-region masking through `query::highlight::tokens`, statement
    splitting through `query::statements::split`, a file bound of 1000 files
    and 1 MiB per file, and deterministic ordering.
  - `ignatius lint [PATH...|-]` with table, JSON and SARIF 2.1.0 output,
    `--min-severity`, `--fail-on`, atomic-output protection and `--force`.
    `ExitCode::Findings = 1` is now part of the documented exit-code contract.
  - Interactive `Ctrl+K !` (`lint-sql`) findings overlay with severity, code,
    line and column; `Enter` jumps the caret, `r` re-lints, `Esc` closes. It
    never connects, writes a file or executes SQL.
  - `docs/design/lint-rules.md` is compared with the build in both directions.
- **Feature `045-migration-runner-and-ledger`**:
  - Pure `src/migrate/` discovery, numeric ordering, SHA-256 checksums, drift
    and missing detection, plan rendering and transaction-control refusal.
  - `ignatius migrate status|plan|apply|verify` with `--dir`, `--to`,
    `--dry-run`, `--allow-production`, table and JSON output, and reviewable
    SQL plans.
  - `ignatius_schema_migrations` ledger, advisory-lock serialization, one
    transaction per migration plus ledger row, and rollback on failure.
  - The reviewed route is the CLI by explicit design (FR-4511): applying schema
    changes from a transient overlay would be a second, weaker audit path.
- **Feature `046-schema-documentation-generator`**:
  - Pure `src/dbdoc/` model with deterministic Markdown, JSON and Mermaid
    renderers, escaping, ordering and truncation reporting.
  - Bounded catalog read for relations, columns, types, defaults, primary and
    foreign keys, indexes, constraints, comments, row estimates and RLS
    policies, capped at 500 relations and 5000 columns.
  - `ignatius docs <target> --schema public --format markdown|json|mermaid`
    with `--output`/`--force`, read-only and free of table rows.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked --lib lint::` | 15 passed |
| `cargo test --locked --lib migrate::` | 9 passed |
| `cargo test --locked --lib dbdoc` | 8 passed |
| `cargo test --locked --lib app::update` | 292 passed |
| `cargo test --locked --lib ui::widgets` | 130 passed |
| `cargo test --locked --test lint_contract` | 10 passed |
| `cargo test --locked --test migration_contract` | 4 passed against live PostgreSQL |
| `cargo test --locked --test dbdoc_contract` | 4 passed against live PostgreSQL |
| `cargo test --locked --test documentation_matches_the_build` | 19 passed |
| `cargo test --locked --lib` | 1507 passed |
| `cargo xtask verify` | Pass, 1917 tests, one semantic skip |

The authoritative `cargo xtask verify` exited successfully with the configured
external build cache and the disposable `postgres:18.6-alpine` plain and TLS
fixtures. Formatting, lints, API documentation, 1507 library tests, 66
PostgreSQL integration tests, 19 documentation matches and every workspace
suite passed. The PostgreSQL 18 socket gate remained a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` was not set; that skip is not live socket
evidence. The disposable services were torn down with `cargo xtask db down`,
and `cargo xtask db status` reported `Not running.`

Live migration evidence covers ordered apply, two ledger rows, idempotent
re-apply, drift refusal before any write (including under `--dry-run`), a
failed migration rolling back its prefix with no ledger row, dry-run writing
nothing, and transaction-control refusal. Live documentation evidence covers a probe schema with a foreign key,
index, check constraint, table and column comments and an RLS policy, plus an
empty schema and a missing schema.

Milestone 11 (Operational Data Lifecycle, Features 047-049) is delivered in
source; its evidence is recorded in Wave 37 above. Native hand use,
screen-reader use and release evidence remain separate from this source
delivery.

## Wave 35 (043-session-state-and-crash-recovery) Delivery - 12 November 2026

Resume on branch `feat/043-session-state-and-crash-recovery`. Feature
`043-session-state-and-crash-recovery` (the third and final slice of Milestone 9
Multi-Buffer Editor & Scratchpad Persistence) has completed implementation and
verification in this working tree:

- **Wave 35 (`043-session-state-and-crash-recovery`)**:
  delivered atomic unsaved-buffer persistence and crash recovery:
  - Pure `src/recovery/` domain engine (`RecoveredBuffer`, `RecoveryJournal`,
    `RecoverySession`) with a versioned JSON journal, RFC3339 timestamps, cursor
    and split-layout capture, and a 1 MiB per-buffer bound.
  - Atomic publication: bytes are written to a sibling temporary file with Unix
    mode `0600` inside a `0700` directory, flushed with `sync_all`, renamed, and
    the directory entry synced where the platform supports it. A journal above
    24 MiB is refused before parsing, and a newer schema version is refused
    without deleting the evidence.
  - `RecoverySession` checkpoint policy: structural changes (tab count, order,
    titles, file paths, split mode) write immediately; ordinary typing is
    throttled to one write every two seconds; a burst followed by an idle
    terminal is flushed by the 250 ms notice tick. A pending crash journal is
    never overwritten, quitting without deciding preserves it, and a clean quit
    writes `clean_exit: true` so the next launch raises no false alarm.
  - Startup integration in `src/cli/interactive.rs`: an unrecovered journal
    becomes `Model.recovery_banner`; a damaged journal is reported in the error
    surface and blocks checkpoints rather than being clobbered. Sessions started
    with history disabled or `--no-history` never persist recovery state.
  - Dieter Rams Field Industrial capsule in `src/ui/widgets/editor.rs`:
    `[CRASH RECOVERY: n UNSAVED BUFFERS] [Ctrl+K r] Restore [Ctrl+K d] Discard`,
    a `, m TRUNCATED` suffix, `OPEN BUFFERS` wording when nothing was edited, and
    stepwise degradation to `^K r/d` in panes too narrow for the full hint.
  - Contextual chords only while the capsule is visible: `Ctrl+K r` restores and
    `Ctrl+K d` discards. Every other chord keeps working while the capsule is on
    screen. Outside the capsule `r` still reloads the object tree and `d` still
    shows a definition. The bindable names `restore-session` and
    `discard-recovery` remain available for explicit configuration.
  - Reducer handling in `src/app/update.rs` restores exact text, cursors, file
    paths, dirty markers, active tab and split layout; it syncs the editor even
    when zero buffers are restorable and reports journal-discard failures
    instead of swallowing them. Edits typed after the capsule appeared are kept
    as additional tabs; restore refuses with an explanation rather than lose one
    when the 16-tab bound would be exceeded.
  - Headless `ignatius recovery` routes in `src/cli/mod.rs`:
    `status [--format table|json]`, non-destructive
    `restore [--format sql|json]`, and `discard`.
  - `tests/session_recovery_contract.rs` (8 tests) covers absent, damaged and
    clean journals, table/JSON status, SQL/JSON restore, non-destructive restore,
    discard idempotence, documentation parity, and one real PTY journey.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked --lib recovery::` | 17 passed |
| `cargo test --locked --lib ui::keymap` | 33 passed |
| `cargo test --locked --lib ui::widgets::editor` | 21 passed |
| `cargo test --locked --lib app::update` | 288 passed |
| `cargo test --locked --lib app::discovery` | 15 passed |
| `cargo test --locked --test session_recovery_contract` | 8 passed |
| `cargo test --locked --test documentation_matches_the_build` | 18 passed |
| `cargo test --locked --lib` | 1468 passed |
| `cargo xtask verify` | Pass, 1859 tests, one semantic skip |

The PTY contract is live evidence about the real binary, not a unit mock: the
test types `SELECT 'survives a kill';` into the client under `script`, waits for
the checkpoint, kills the whole process group with `SIGKILL`, then proves that
`ignatius recovery status` reports an unrecovered session, `ignatius recovery
restore` returns the typed SQL, a relaunch renders `CRASH RECOVERY` on screen,
and pressing `Ctrl+Q` without choosing preserves the journal rather than
replacing it with the empty workspace.

The full gate also exposed a pre-existing shared-database race: the INSERT
contract test left `insert_contract_probe` in `public`, and the identical-schema
diff contract compared `public` with itself while that table existed. The diff
contract now uses a dedicated `diff_identical` schema, so the two tests no longer
depend on execution order. No product behaviour changed for that fix.

The authoritative `cargo xtask verify` exited successfully with the
disposable `postgres:18.6-alpine` plain and TLS fixtures running. Formatting,
lints, API documentation, 1468 library tests, 80 CLI-contract tests, 66
PostgreSQL integration tests, 18 documentation matches, 8 session recovery
tests, 84 release-contract tests, 8 terminal-restoration tests and every other
workspace suite passed. The workspace total was 1859 tests. Plain and TLS
database gates passed. The run used the configured external build cache at
`/Volumes/UtilityBuildCache/Storage/Build/cargo` with no override; the toolchain
was Homebrew Rust/Cargo 1.99.1. The semantic
Unix-socket gate remained a skip because `IGNATIUS_TEST_PG_SOCKET_URI` was not
set, and that skip is not live socket evidence. The disposable services were
torn down with `cargo xtask db down` after the run, and `cargo xtask db status`
reported `Not running.` No tag, signing, release, push or publication operation
was performed.

Milestone 9 is complete in source: Features 041, 042 and 043 are implemented and
covered by their focused and full gates. Native hand use in Warp, Windows
Terminal and Linux terminals, screen-reader use, live resize, and a real
power-loss or kernel-panic test remain outside this evidence. The journal is per
data directory, not per process, so concurrent clients sharing one data
directory share one recovery slot. Milestone 10 (Developer Workflow & CI
Automation) is delivered in source: Features 044, 045 and 046 are verified and
recorded in Wave 36. Milestone 11 (Operational Data Lifecycle) is delivered in
source: Features 047, 048 and 049 are verified and recorded in Wave 37.

## Wave 34 (042-persistent-scratchpad-and-snippet-library) Delivery - 12 November 2026

Resume on branch `feat/042-persistent-scratchpad-and-snippet-library`. Feature
`042-persistent-scratchpad-and-snippet-library` (the second slice of Milestone 9 Multi-Buffer Editor & Scratchpad Persistence)
has completed implementation and verification:

- **Wave 34 (`042-persistent-scratchpad-and-snippet-library`)**:
  delivered the snippet and scratchpad library slice:
  - Pure `src/snippet/` domain engine for managing curated built-in and user-saved SQL snippets
    (`Snippet`, `SnippetCategory`: `All`, `Admin`, `Performance`, `Patterns`, `User`, `SnippetLibrary`),
    category filtering and cycling, search queries, path-traversal safety boundaries, and atomic file persistence.
  - Curated catalog of 8 production PostgreSQL query templates:
    `cache-hit-ratio`, `table-sizes`, `active-locks`, `index-bloat`, `kill-idle-tx`, `keyset-pagination`, `upsert-conflict`, `audit-trigger`.
  - Integrated `SnippetLibraryState` into `Model` in `src/app/model.rs` and wired reducer handlers in `src/app/update.rs`
    with automatic buffer synchronization and new buffer tab creation.
  - Dedicated chord and configurable key binding in `src/ui/keymap.rs`, `docs/design/keymap.md`, and `README.md`:
    - `Ctrl+K ;` (`snippet-library`): open snippet and scratchpad library overlay.
  - Dieter Rams Field Industrial snippet browser overlay in `src/ui/widgets/overlays.rs`:
    - Top hardware capsules: `[SNIPPETS: n/total]`, `[CATEGORY: ALL | ADMIN | PERFORMANCE | PATTERNS | USER]`, `[SCOPE: BUILT-IN | USER]`.
    - Split-pane layout: 40% snippet list with category pills on left; 60% syntax-highlighted SQL preview with description and usage notes on right.
    - Quick actions: `Enter` insert into active editor buffer, `n` open in new editor tab, `Tab` cycle category, `a` save current buffer as snippet, `d` delete user snippet, `Esc` dismiss.
  - Headless scriptable CLI subcommand `ignatius snippet` in `src/cli/mod.rs`:
    - `ignatius snippet list [--category <CAT>] [--format table|json]`
    - `ignatius snippet show <NAME> [--format sql|json]`
    - `ignatius snippet add <NAME> [--title <TITLE>] [--description <DESC>] [--category <CAT>] [--sql <SQL> | --file <PATH>]`
  - Comprehensive acceptance integration contract test suite in `tests/snippet_contract.rs` (5 tests passing) and sidecar unit tests in `src/snippet/tests.rs` (7 tests passing).
  - Full verification battery passed cleanly (`cargo xtask verify`).

## Wave 33 (041-multi-tab-and-split-editor-buffers) Delivery - 12 November 2026

Resume on branch `feat/041-multi-tab-and-split-editor-buffers`. Feature
`041-multi-tab-and-split-editor-buffers` (the first slice of Milestone 9 Multi-Buffer Editor & Scratchpad Persistence)
has completed implementation and verification:

- **Wave 33 (`041-multi-tab-and-split-editor-buffers`)**:
  delivered the first M9 multi-tab and split-buffer editing slice:
  - Pure `src/buffer/` domain engine for managing up to 16 concurrent SQL editor buffers
    (`EditorBuffer`, `BufferManager`, `EditorSplitMode` with `None`, `Vertical`, and `Horizontal`),
    independent undo/redo stacks, cursor coordinates, file path mappings, dirty status indicators,
    and multi-file preloading (`load_files`).
  - Integrated `BufferManager` into `Model` in `src/app/model.rs` with bidirectional synchronization
    (`sync_active_buffer_from_editor`, `sync_editor_from_active_buffer`) ensuring backward compatibility
    with existing completions, formatters, and query runners.
  - Dedicated chords and configurable key bindings in `src/ui/keymap.rs`, `docs/design/keymap.md`, and `README.md`:
    - `Ctrl+K =` (`new-buffer`): create new SQL editor buffer tab (up to 16).
    - `Ctrl+K -` (`close-buffer`): close active buffer and refocus adjacent tab, or reset lone buffer.
    - `Ctrl+K }` (`next-buffer`): cycle to next editor tab.
    - `Ctrl+K {` (`prev-buffer`): cycle to previous editor tab.
    - `Ctrl+K \` (`split-buffer`): toggle split-pane layout (`None` -> `Vertical` side-by-side -> `Horizontal` stacked).
  - Tactile Dieter Rams Field Industrial Tab Bar & Split Layout in `src/ui/widgets/editor.rs`:
    - Status capsules: `[BUFFERS: n/16]`, `[SPLIT: OFF | VERTICAL | HORIZONTAL]`.
    - Active tab highlighted in warm phosphor amber (`#FBBF24` / `Token::Focus`) with modification asterisk `*`.
    - Inactive tabs in calm slate grey; split secondary buffer highlighted with cool blue `[SPLIT: ...]`.
    - Split-pane rendering with high-contrast vertical (`│`) and horizontal (`─`) delimiters.
  - Non-interactive CLI multi-file preloading in `src/cli/mod.rs` and `src/cli/interactive.rs`:
    - `ignatius --file <PATH>...` or `ignatius connect ... --file <PATH>...` pre-loads multiple files into distinct tabs on startup.
  - Comprehensive acceptance contract integration test suite in `tests/multi_buffer_contract.rs` and unit tests in `src/buffer/tests.rs` and `src/ui/widgets/editor/tests.rs`.
  - Full verification battery passed cleanly (`cargo xtask verify`).

## Wave 32 (040-synthetic-test-fixture-generator) Delivery - 12 November 2026

Resume on branch `feat/040-synthetic-test-fixture-generator`. Feature
`040-synthetic-test-fixture-generator` (completing Milestone 8 Cross-Environment Synchronization & Masking)
has completed implementation and verification:

- **Wave 32 (`040-synthetic-test-fixture-generator`)**:
  delivered the final M8 synthetic data generation and seeding slice:
  - Pure `src/seed/` domain engine for deterministic, reproducible pseudo-random number generation
    (`DeterministicPrng` using Knuth 64-bit linear congruential constants), intelligent strategy inference
    (`SeedStrategy`: `IntegerSequence`, `IntegerRange`, `NumericDecimal`, `UuidV4`, `PersonName`, `Email`,
    `CompanyName`, `PhoneNumber`, `Address`, `City`, `Country`, `BooleanRatio`, `DateRange`, `TimestampRange`,
    `EnumChoice`, `ForeignKeySample`, `ConstantText`), column generator mapping (`ColumnGenerator`),
    referential integrity table orchestrator (`TableGenerator`, `generate_fixtures` with DAG parent PK pool sampling),
    and serialization formatters (`render_sql`, `render_jsonl`, `render_csv`, `render_table`).
  - Live PostgreSQL catalog analyzer in `Session::analyze_seed_plan` and transactional batch executor
    in `Session::execute_synthetic_seed`, discovering base tables in topological insertion order, primary keys,
    single-column foreign keys, and enum definitions from `pg_enum`.
  - Headless scriptable CLI subcommand `ignatius seed`:
    - `-s, --schema <SCHEMA>`, `-t, --table <TABLE>`: schema and table filtering.
    - `-n, --rows <ROWS>`: number of synthetic rows to generate per table (default: 10).
    - `--seed <SEED>`: 64-bit deterministic seed for reproducible mock fixture generation (default: 42).
    - `--insert`: directly executes generated fixtures within an atomic database transaction.
    - `-f, --format sql|jsonl|csv|table`: multiple machine-readable and human-readable output formats.
    - `-o, --output <PATH>`, `--force`: destination file with overwrite protection.
  - Interactive Field Industrial TUI Synthetic Seeding Cockpit on `Ctrl+K +` (`synthetic-seed`):
    - Dieter Rams hardware capsules: `[TABLES]`, `[ROWS/TABLE]`, `[PRNG SEED]`, `[TOTAL ROWS]`, `[INTEGRITY]`.
    - Tabbed cockpit: `[1] Table Generator Strategies` (split-pane showing topological table list and column-level inferred strategies),
      `[2] Generated Fixture Preview` (previewing actual synthesized rows).
    - Hotkeys: `[1]`/`[2]` tab switching, `[s]` cycle PRNG seed, `[n]` cycle row target (5, 10, 25, 50, 100), `[r]` refresh, `Esc` close.
  - Comprehensive contract integration test suite in `tests/synthetic_seed_contract.rs` verified against live PostgreSQL container.
  - Full verification battery passed cleanly (`cargo xtask verify`).

## Wave 31 (039-cross-database-copy-and-sync-pipelines) Delivery - 12 November 2026

Resume on branch `feat/039-cross-database-copy-and-sync-pipelines`. Feature
`039-cross-database-copy-and-sync-pipelines` (the second M8 Cross-Environment Synchronization & Masking slice)
has completed implementation and verification:

- **Wave 31 (`039-cross-database-copy-and-sync-pipelines`)**:
  delivered the second M8 cross-environment synchronization slice:
  - Pure `src/sync/` domain engine for topological DAG ordering via Kahn's algorithm over foreign key
    dependencies (`TableKey`, `ForeignKeyEdge`, `DependencyNode`, `DependencyGraph`), calculating
    deterministic parent-first insertion order and reverse child-first truncation order, detecting cycles
    (`has_cycles`, `cyclic_tables`), and tracking transfer progress (`SyncTableStatus`, `SyncTableProgress`, `SyncReport`).
  - Live PostgreSQL catalog extractor in `Session::discover_table_dependencies` and streaming binary COPY
    executor in `Session::execute_sync_pipeline` and `Session::copy_table_to_target` (streaming 64 KiB chunks
    directly between source socket and target socket with bounded memory overhead).
  - Headless scriptable CLI subcommand `ignatius sync`:
    - `-s, --source <SOURCE_TARGET>`: source database connection target.
    - `-t, --target <TARGET_TARGET>`: target database connection target.
    - `--schema <SCHEMA>`, `--table <TABLE>`: schema and table filtering.
    - `--truncate`, `--cascade`: reverse-topological target table clearing before insertion.
    - `--dry-run`: safe-by-default execution planning and row-count verification without writes.
    - `-f, --format table|json|plain`, `-o, --output`, `--force`: report formatting and overwrite protection.
  - Interactive Field Industrial TUI Cross-Database Sync Pipelines cockpit on `Ctrl+K |` (`data-sync`):
    - Dieter Rams hardware capsules: `[TABLES]`, `[TOPOLOGY]`, `[MODE]`, `[TRUNCATE]`, `[PROTOCOL]`.
    - Tabbed view: `[1] Dependency Graph & Sync Plan` (topological insertion order with in-degree and parent relationships),
      `[2] Live Transfer Telemetry` (live rows copied, bytes transferred, elapsed time, status).
    - Hotkeys: `[1]`/`[2]` quick tab switching, `[d]` toggle dry-run, `[t]` toggle truncate, `[r]` refresh, `Esc` close.
  - Comprehensive contract integration test suite in `tests/sync_pipeline_contract.rs` verified against live PostgreSQL container.
  - Full verification battery passed cleanly (`cargo xtask verify`).

## Wave 30 (038-data-masking-and-anonymization-rules) Delivery - 12 November 2026

Resume on branch `feat/038-data-masking-and-anonymization-rules`. Feature
`038-data-masking-and-anonymization-rules` (the first M8 Cross-Environment Synchronization & Masking slice)
has completed implementation and verification:

- **Wave 30 (`038-data-masking-and-anonymization-rules`)**:
  delivered the first M8 cross-environment data protection slice:
  - Pure `src/mask/` domain engine for heuristic PII discovery (`Email`, `Phone`, `PersonName`, `Financial`,
    `NationalId`, `Address`, `Secret`, `GenericSensitive`), deterministic SQL transformation synthesis
    (`Email`, `Phone`, `FullName`, `HashHex`, `Redact`, `Nullify`, `RandomNumber`, `CustomSql`),
    virtual view generator (`CREATE OR REPLACE VIEW ... AS SELECT ...`), and aligned tabular, JSON,
    plain text, and executable SQL formatters.
  - Live PostgreSQL catalog analyzer in `Session::analyze_data_masking` scanning `information_schema.columns`
    and `information_schema.tables` with configurable schema filtering and PII confidence scoring.
  - Headless scriptable CLI subcommand `ignatius mask-rules`:
    - `-s, --schema <SCHEMA>`: schema scoping.
    - `--view-prefix <PREFIX>`: configurable view naming prefix (default `masked_`).
    - `-f, --format table|json|plain|sql`, `-o, --output`, `--force`: scriptable machine, terminal, and DDL script output.
  - Interactive Field Industrial TUI Data Masking & Anonymization overlay on `Ctrl+K )` (`data-masking`):
    - Teenage Engineering / Dieter Rams status capsules: `[CANDIDATES]`, `[POLICIES]`, `[VIEW PREFIX]`, `[ENGINE]`.
    - Tabbed view: `[1] Sensitive Columns & Rules` (with live in-place rule cycling via `Space`/`Enter`),
      `[2] Generated Masked Views SQL` (full DDL preview).
    - Hotkeys: `[1]`/`[2]` quick tab switching, `[Space]`/`[Enter]` cycle masking rule, `[c]` copy generated SQL to clipboard via OSC 52, `[r]` refresh, `Esc` close.
  - Comprehensive contract integration test suite in `tests/mask_rules_contract.rs` verified against live PostgreSQL container.
  - Full verification battery passed cleanly (`cargo xtask verify`: formatting, lints, API docs, 1402 unit tests, 18 documentation contract tests, and database-backed test suite).

## Wave 29 (037-connection-pool-and-pgbouncer-telemetry) Delivery - 12 November 2026

Resume on branch `feat/037-connection-pool-and-pgbouncer-telemetry`. Feature
`037-connection-pool-and-pgbouncer-telemetry` (the fourth and final M7 Enterprise Observability & Query Forensics slice)
has completed implementation and verification:

- **Wave 29 (`037-connection-pool-and-pgbouncer-telemetry`)**:
  delivered the fourth and concluding M7 enterprise observability slice:
  - Pure `src/pool/` domain engine for PgBouncer pool metrics (`cl_active`, `cl_waiting`, `sv_active`,
    `sv_idle`, `sv_used`, `maxwait`, pooling modes), PostgreSQL server connection exhaustion telemetry
    (`max_connections`, `superuser_reserved_connections`, usable application limit, headroom,
    and state breakdown), blocked and waiting client forensics, and aligned tabular, JSON, and plain text renderers.
  - Live PostgreSQL and PgBouncer probe in `Session::connection_pool_telemetry` that detects PgBouncer administrative
    consoles (`SHOW POOLS; SHOW STATS;`) and falls back smoothly to grouping `pg_stat_activity`
    and analyzing wait events for direct PostgreSQL connections.
  - Headless scriptable CLI subcommand `ignatius pool-stats`:
    - `-s, --section all|pools|server|wait`: diagnostic section filtering.
    - `-f, --format table|json|plain`, `-o, --output`, `--force`: scriptable machine/terminal output.
  - Interactive Field Industrial TUI Connection Pool & PgBouncer Telemetry overlay on `Ctrl+K *` (`connection-pool`):
    - Teenage Engineering / Dieter Rams status capsules: `[MODE]`, `[SATURATION]`, `[HEADROOM]`, `[ACTIVE]`, `[IDLE]`, `[WAIT QUEUE]`, `[POOLS]`.
    - Tabbed navigation across `[1] Pool Allocations & Queues`, `[2] Server Connections & Saturation` (with visual ASCII saturation progress bar and state breakdown), and `[3] Client Wait Forensics` (dual-pane table and query detail inspector).
    - Hotkeys: `[1]`/`[2]`/`[3]` quick tab switching, `[c]` copy waiting client SQL query to clipboard via OSC 52, `[r]` refresh, `Esc` close.
  - Comprehensive contract integration test suite in `tests/pool_telemetry_contract.rs` verified against live PostgreSQL container.
  - Full verification battery passed cleanly (`cargo xtask verify`: formatting, lints, API docs, 1397 unit tests, 18 documentation contract tests, and database-backed test suite).

## Wave 28 (036-transaction-and-wal-observability) Delivery - 12 November 2026

Resume on branch `feat/036-transaction-and-wal-observability`. Feature
`036-transaction-and-wal-observability` (the third M7 Enterprise Observability & Query Forensics slice)
has completed implementation and verification:

- **Wave 28 (`036-transaction-and-wal-observability`)**:
  delivered the third M7 enterprise observability slice:
  - Pure `src/telemetry/` domain engine for transaction throughput metrics, commit/rollback ratios,
    checkpointer and background writer telemetry (`pg_stat_checkpointer` on PG 17+ and `pg_stat_bgwriter`
    on PG 14-16), Write-Ahead Logging (WAL) write volumes, buffer full pressure events, archiver telemetry,
    database-level deadlocks and temp file disk spills, transaction ID (XID) freeze horizons, and streaming
    replication standby lag tracking with aligned tabular, JSON, and plain text formatters.
  - Live PostgreSQL catalog query in `Session::wal_and_transaction_telemetry` probing checkpointer,
    WAL, database statistics, database/table frozen XID horizons, and replication standbys.
  - Headless scriptable CLI subcommand `ignatius wal-stats`:
    - `-s, --section all|checkpointer|wal|transactions|freeze|replication`: diagnostic section filtering.
    - `-f, --format table|json|plain`, `-o, --output`, `--force`: scriptable machine/terminal output.
  - Interactive Field Industrial TUI Transaction & WAL Observability overlay on `Ctrl+K &` (`wal-observability`):
    - Teenage Engineering / Dieter Rams status capsules: `[COMMITS]`, `[ROLLBACK]`, `[WAL WRITE]`, `[CHECKPOINTS]`, `[MAX XID AGE]`, `[STANDBYS]`.
    - Tabbed view: `[1] Checkpoints & WAL` (dual-column engine & WAL metrics), `[2] Transactions & XID Freeze` (database commit/rollback ratios, deadlocks, and XID wraparound horizon bars), `[3] Replication & Standbys` (dual-pane standby list & node inspector).
    - Hotkeys: `[1]`/`[2]`/`[3]` quick tab switching, `[r]` refresh, `Esc` close.
  - Comprehensive contract integration test suite in `tests/wal_observability_contract.rs` verified against live PostgreSQL container.
  - Full verification battery passed cleanly (`cargo xtask verify`: formatting, lints, API docs, 1393 unit tests, 18 documentation contract tests, and database-backed test suite).

## Wave 27 (035-index-advisor-and-bloat-forensics) Delivery - 12 November 2026

Resume on branch `feat/035-index-advisor-and-bloat-forensics`. Feature
`035-index-advisor-and-bloat-forensics` (the second M7 Enterprise Observability & Query Forensics slice)
has completed implementation and verification:

- **Wave 27 (`035-index-advisor-and-bloat-forensics`)**:
  delivered the second M7 observability and query performance forensics slice:
  - Pure `src/advisor/` domain engine for index redundancy detection (exact duplicate and
    prefix-covered index matching), lock-free B-tree page bloat estimation, unindexed
    foreign key opportunity detection, HypoPG hypothetical index evaluation, overall
    index health scoring (`0..100%`), reclaimable disk space calculation, non-blocking remediation
    SQL generation (`DROP INDEX CONCURRENTLY`, `REINDEX INDEX CONCURRENTLY`, `CREATE INDEX CONCURRENTLY`),
    and aligned tabular, JSON, and plain text renderers.
  - Live PostgreSQL catalog query in `Session::analyze_indexes` and HypoPG harness with automatic
    cleanup guarantees in `Session::test_hypothetical_index`.
  - Headless scriptable CLI subcommand `ignatius index-advisor`:
    - `-s, --section all|redundant|bloat|unindexed|hypo`: diagnostic section filtering.
    - `-f, --format table|json|plain`, `-o, --output`, `--force`: scriptable machine/terminal output.
    - `--min-size <MB>`: noise reduction filtering by minimum index size.
  - Interactive Field Industrial TUI Index Advisor & Bloat Forensics overlay on `Ctrl+K ^` (`index-advisor`):
    - Teenage Engineering / Dieter Rams status capsules: `[HEALTH]`, `[RECLAIMABLE]`, `[REDUNDANT]`, `[BLOATED]`, `[UNINDEXED FK]`, `[HYPOPG]`.
    - Tabbed dual-pane view: `[1] Redundant & Unused`, `[2] B-Tree Bloat`, `[3] Unindexed FKs` with active cursor selection, details pane with suggested remediation SQL preview.
    - Hotkeys: `[e]` load suggested non-blocking DDL into editor with undo support, `[c]` copy SQL to clipboard via OSC 52, `[1]`/`[2]`/`[3]` quick tab switching.

## Wave 26 (034-query-performance-and-stat-statements) Delivery - 12 November 2026

Resume on branch `feat/034-query-performance-and-stat-statements`. Feature
`034-query-performance-and-stat-statements` (the first M7 Enterprise Observability slice)
has completed implementation and verification:

- **Wave 26 (`034-query-performance-and-stat-statements`)**:
  delivered the first M7 observability and query forensics slice:
  - Pure `src/perf/` domain engine for query execution forensics from `pg_stat_statements`,
    buffer cache hit ratio calculation (`shared_blks_hit` vs `shared_blks_read`), duration
    distribution formatters (min, max, mean, stddev), snippet sanitization, and aligned
    tabular, JSON, and plain text renderers.
  - Live PostgreSQL catalog query in `Session::query_performance` with safe preflight checking
    for `pg_catalog.pg_extension`, and `Session::reset_performance_stats` (`SELECT pg_stat_statements_reset()`).
  - Headless scriptable CLI subcommand `ignatius profile-queries`:
    - `--sort mean|total|calls|hit-ratio|io|rows`: dynamic ranking across all key latency and resource metrics.
    - `--limit`, `--min-calls`: query set sizing and noise filtering.
    - `--format table|json|plain`, `--output`, `--force`: flexible machine/script integration.
    - `--reset`: reset statement metrics safely from the command line.
  - Interactive Field Industrial TUI Query Performance Forensics overlay on `Ctrl+K %` (`query-performance`):
    - Teenage Engineering / Dieter Rams hardware status capsules: `HIT RATIO`, `TRACKED`, `CALLS`, `EXEC TIME`, `SORT`.
    - Dual-pane layout: ranked query list (top) with high-contrast active cursor and full statement inspector (bottom) detailing execution timing (min, max, mean, stddev) and buffer block I/O.
    - Hotkey sort switching (`[m]`, `[t]`, `[c]`, `[r]`, `[h]`), editor load (`[e]`), and guarded statistics reset prompt (`[!]` / `[Enter]`).

## Wave 25 (033-listen-notify-and-maintenance-ops) Delivery - 11 November 2026

Resume on branch `feat/033-listen-notify-and-maintenance-ops`. Feature
`033-listen-notify-and-maintenance-ops` (the eighth M6 pgAdmin replacement parity slice)
has completed implementation and verification:

- **Wave 25 (`033-listen-notify-and-maintenance-ops`)**:
  delivered the eighth M6 full pgAdmin replacement slice:
  - Pure `src/ops/` domain engine for maintenance operation building (`VACUUM`, `ANALYZE`, `REINDEX`, `CLUSTER`),
    table lock level estimation (`AccessExclusiveLock` vs `ShareUpdateExclusiveLock`), pub/sub SQL building
    (`LISTEN`, `UNLISTEN`, `NOTIFY`), and aligned tabular / JSON telemetry rendering.
  - Live PostgreSQL background notification capture via `tokio_postgres::AsyncMessage::Notification`
    stored in `Session::notifications`, and primitives in `Session::listen_channel`, `Session::unlisten_channel`,
    `Session::notify_channel`, `Session::execute_maintenance`, and `Session::query_maintenance_progress`.
  - Headless scriptable CLI subcommands:
    - `ignatius listen`: monitors pub/sub channels with `--timeout`, `--format table|jsonl|plain`, and `--output`.
    - `ignatius notify`: dispatches notifications with optional payloads.
    - `ignatius maintain`: runs `vacuum`, `analyze`, `reindex`, and `progress` with `--confirm-production`, `--format`, and `--output`.
  - Interactive TUI Maintenance Operations & Pub/Sub Monitor overlay on `Ctrl+K >` (`maintenance-ops`):
    - `[1] Pub/Sub Monitor`: active channel list, target input, captured notification stream, and `[c]` clear buffer.
    - `[2] Maintenance Runner`: target selection, `[v]` operation cycling, estimated lock severity, production guard toggle (`[p]`), and `[r]` execution.
    - `[3] Live Progress Telemetry`: active background maintenance operations from `pg_stat_progress_vacuum`, `pg_stat_progress_cluster`, and `pg_stat_progress_create_index`.
    - `[e]` loads generated maintenance SQL directly into the SQL editor buffer as an undoable edit (`Ctrl+Z`).

## Wave 24 (032-plpgsql-routine-runner-and-profiler) Delivery - 11 November 2026

Resume on branch `feat/032-plpgsql-routine-runner-and-profiler`. Feature
`032-plpgsql-routine-runner-and-profiler` (the seventh M6 pgAdmin replacement parity slice)
has completed implementation and verification:

- **Wave 24 (`032-plpgsql-routine-runner-and-profiler`)**:
  delivered the seventh M6 full pgAdmin replacement slice:
  - Pure `src/routine/` domain engine for routine signature discovery (`pg_proc`),
    typed parameter binding and default fallback, safe test harness SQL synthesis
    wrapped in transactional savepoints (`BEGIN; SAVEPOINT ...; ROLLBACK;`),
    notice capture (`RAISE NOTICE/WARNING/INFO`), and `plpgsql_check` / static analysis profiling.
  - Live PostgreSQL catalog and execution primitives in `Session::discover_routines`,
    `Session::execute_routine`, and `Session::profile_routine`.
  - Headless scriptable CLI subcommands:
    - `ignatius run-routine`: executes functions and procedures with `-a/--param`, `--rollback`, `--confirm-production`, `--format table|json`, and `--output`.
    - `ignatius profile-routine`: performs static and catalog code profiling with `--format table|json`, `--output`, and `--force`.
  - Interactive TUI Routine Runner and Profiler overlay on `Ctrl+K (` (`routine-runner`):
    - `[1] Select Routine`: catalog routine list, schema filtering, kind badges (`FUNCTION`, `PROCEDURE`, `AGGREGATE`), return types.
    - `[2] Arguments & Test Harness`: parameter binding, default indicators, `[s]` savepoint rollback toggle, `[r]` execution, notice stream, and tabular results.
    - `[3] Profiler & Findings`: severity-classified findings (`ERROR`, `WARNING`, `INFO`, `STYLE`), line numbers, statement hints, and routine source preview.
    - `[e]` loads routine invocation SQL directly into the SQL editor buffer as an undoable edit (`Ctrl+Z`).

## Wave 23 (028-data-import-export-and-backup) Delivery - 11 November 2026

Resume on branch `feat/028-data-import-export-and-backup`. Feature
`028-data-import-export-and-backup` (the sixth M6 pgAdmin replacement parity slice)
has completed implementation and verification:

- **Wave 23 (`028-data-import-export-and-backup`)**:
  delivered the sixth M6 full pgAdmin replacement slice:
  - Pure `src/transfer/` streaming transfer engine for COPY import/export (CSV, TSV, JSONL, SQL INSERT, Binary),
    automatic delimiter detection, header parsing, column type inference, and subprocess-isolated
    `pg_dump`/`pg_restore` command construction with credential redaction.
  - Live PostgreSQL streaming primitives in `Session::execute_import` and `Session::execute_export`
    streaming 64KB chunks through `tokio_postgres::CopyInSink` and `tokio_postgres::CopyOutStream`
    with transactional safety (`BEGIN; ... COMMIT;`), dry-run preview, and rollback on error.
  - Headless scriptable CLI subcommands:
    - `ignatius import`: streams delimiter-delimited files or JSONL into PostgreSQL with transactional safety and production confirmation guards (`--confirm-production`). JSONL never worked (see the 21 December entry on transfer formats).
    - `ignatius export`: streams queries or tables into CSV, TSV, JSONL, or SQL INSERT format to stdout or output files with overwrite protection (`--force`). JSONL and SQL output was CSV (see the 21 December entry on transfer formats).
    - `ignatius backup`: builds and executes `pg_dump` jobs with `--dry-run` inspection and credential redaction.
    - `ignatius restore`: builds and executes `pg_restore` jobs with `--dry-run` inspection and credential redaction.
  - Interactive TUI Data Import Wizard overlay on `Ctrl+K <` (`import-data`):
    - `[1] Source File`: file path input, format detection, delimiter override, header toggle, and live row sample preview.
    - `[2] Column Mapping`: target column mapping list, automatic type inference, `Space` toggle to skip columns, and arrow navigation.
    - `[3] Review & Run`: live `COPY` SQL preview, `d` dry-run toggle, transactional rollback guarantee, and `Enter` execution into results.

## Wave 22 (030-visual-schema-designer-and-migrations) Delivery - 11 November 2026

Resume on branch `feat/030-visual-schema-designer-and-migrations`. Feature
`030-visual-schema-designer-and-migrations` (the fifth M6 pgAdmin replacement parity slice)
has completed implementation and verification:

- **Wave 22 (`030-visual-schema-designer-and-migrations`)**:
  delivered the fifth M6 full pgAdmin replacement slice:
  - Pure `src/migration/` schema diff, visual table designer, and transactional migration engine
    comparing tables, columns, constraints, and indexes to synthesize reviewable `BEGIN; ... COMMIT;`
    migration scripts, visual tree diffs (`+`, `~`, `-`), and structured JSON reports.
  - Live `pg_catalog` schema extractors `Session::schema_snapshot` and `Session::schema_diff`.
  - `ignatius diff` CLI subcommand supporting single-database dual-schema and cross-database comparisons
    with `--source-schema`, `--target-schema`, `--target2`, `--format sql|tree|json`, and `--output`.
  - Interactive TUI Schema Diff, Table Designer, and Migration Generator overlay on `Ctrl+K k` (`schema-diff`):
    `[1]`/`[2]`/`[3]` tabs, column focus navigation, live DDL preview, `[r]` live refresh, and `[e]`/`Enter`
    transactional migration drafting into the SQL editor buffer with undo support.

## Wave 21 (031-roles-privileges-and-rls-auditor) Delivery - 9 November 2026

Resume on branch `feat/031-roles-privileges-and-rls-auditor`. Feature
`031-roles-privileges-and-rls-auditor` (the fourth M6 pgAdmin replacement parity slice)
has completed implementation and verification:

- **Wave 21 (`031-roles-privileges-and-rls-auditor`)**:
  delivered the fourth M6 full pgAdmin replacement slice:
  - Pure `src/audit/` security analysis engine structuring role hierarchies, ACL privilege
    matrices, and Row-Level Security (`RLS`) policy posture.
  - Live `pg_catalog` and `information_schema` extraction via `Session::security_audit`
    querying `pg_roles`, `pg_auth_members`, `pg_tables`, `pg_policy`, and `information_schema.table_privileges`.
  - `ignatius audit` CLI subcommand with `--section roles|rls|grants`, `--schema`,
    `--format table|json`, and atomic streaming export (`--output`).
  - Interactive TUI Security & RLS Auditor overlay on `Ctrl+K t` (`security-audit`):
    `Up`/`Down` navigation, `s` or `1`/`2`/`3` section switching, `r` live snapshot refresh,
    and `e` or `Enter` reviewed remediation / role / grant SQL drafting into the SQL editor buffer.

## Wave 20 (029-server-activity-and-locks-dashboard) and Wave 19 Delivery - 9 November 2026

Resume from `main` on branch `feat/029-server-activity-and-locks-dashboard`. Feature
`029-server-activity-and-locks-dashboard` (the third M6 pgAdmin replacement parity slice)
and Wave 19 ([PR61](https://github.com/tkomane/ignatius/pull/61), merged at `4b85a92`)
have completed implementation and verification:

- **Wave 19 ([PR61](https://github.com/tkomane/ignatius/pull/61), merged at `4b85a92`)**:
  delivered Feature `027-deep-catalog-and-ddl-generator`: pure `src/ddl/` engine,
  `Session::generate_ddl` `pg_catalog` extractor, `ignatius ddl` CLI subcommand, and
  interactive TUI `Ctrl+K d` Definition overlay enhancements (Toggle DROP and Load in Editor).
- **Wave 20 (`029-server-activity-and-locks-dashboard`)**:
  delivered the third M6 full pgAdmin replacement slice:
  - Pure `src/activity/` layout and hierarchy engine parsing `pg_stat_activity` backend
    records, database health metrics (commits, rollbacks, cache hit ratio, deadlocks, temp files),
    and building the multi-root hierarchical lock blocker tree (`LocksTree`).
  - Live `pg_catalog` extraction via `Session::server_activity` querying `pg_stat_activity`,
    `pg_locks`, and `pg_stat_database`.
  - `ignatius activity` CLI subcommand with `--locks` blocker tree visualization,
    `--format table|json`, and atomic streaming export (`--output`).
  - Interactive TUI Server Activity & Locks Dashboard overlay on `Ctrl+K j` (`server-activity`):
    `Up`/`Down` process selection, `l` table/tree view toggle, `r` live snapshot refresh,
    and `c` (cancel backend) / `x` (terminate backend) drafted review scripts in the SQL editor.

## Wave 19 (027-deep-catalog-and-ddl-generator) and Wave 18 Delivery - 9 November 2026

Resume from `main` on branch `feat/027-deep-catalog-and-ddl-generator`. Feature
`027-deep-catalog-and-ddl-generator` (the second M6 pgAdmin replacement parity slice)
and Wave 18 ([PR60](https://github.com/tkomane/ignatius/pull/60), merged at `8d460b9`)
have completed implementation and verification:

- **Wave 18 ([PR60](https://github.com/tkomane/ignatius/pull/60), merged at `8d460b9`)**:
  delivered Feature `026-schema-er-diagrams`: pure `src/diagram/` layout engine,
  `Session::schema_graph` extractor, `ignatius diagram` CLI exporter (`mermaid`,
  `dot`, `svg`, `ascii`, `unicode`), and `Ctrl+K m` interactive TUI ER diagram
  overlay with neighbourhood filtering (`1-hop`/`2-hop`), with all 16 hosted
  GitHub Actions CI and CodeQL checks passing on `main`.
- **Wave 19 (`027-deep-catalog-and-ddl-generator`)**:
  delivered the second M6 full pgAdmin replacement slice:
  - Pure `src/ddl/` synthesis engine generating deterministic PostgreSQL DDL
    scripts across enums, sequences, tables (with primary/foreign keys, unique/check
    constraints, non-duplicate secondary indexes, and triggers), views, materialized
    views, overloaded routines (functions/procedures), and extensions.
  - Live `pg_catalog` metadata extraction via `Session::generate_ddl`.
  - `ignatius ddl` CLI subcommand (`--schema`, `--object`, `--drop`, `--output`, `--force`).
  - Interactive TUI Definition / DDL overlay enhancements on `Ctrl+K d` (`show-definition`):
    `d` to Toggle DROP (`DROP ... IF EXISTS ... CASCADE;`) and `e` / `Enter` to Load in
    Editor as an undoable edit buffer.

## Wave 18 (026-schema-er-diagrams) and Waves 16-17 Delivery - 8 November 2026

Resume from `main` on branch `feat/026-schema-er-diagrams`. The first M6 full pgAdmin
replacement parity slice (`026-schema-er-diagrams`), along with PRs #40, #55, #56,
#58, and #59, has completed implementation and verification:

- **Dependabot toolchain and dependency updates**:
  - `PR40` (`2751c39`): pinned `dtolnay/rust-toolchain`.
  - `PR55` (`47b244c`): updated `github/codeql-action` to `v4.39.3`.
  - `PR56` (`3dc6f43`): bumped `toml` to `1.2.0+spec-1.1.0` and `unicode-width` to `0.2.3`.
- **Wave 16 ([PR58](https://github.com/tkomane/ignatius/pull/58), merged at `5d4e5ba`)**:
  reconciled `docs/status.md`, `docs/operations/verification.md`, and roadmap
  records through Wave 15 (`PR57`).
- **Wave 17 ([PR59](https://github.com/tkomane/ignatius/pull/59), merged at `067688f`)**:
  delivered the `M6: Full pgAdmin Replacement Parity` architectural plan
  (`docs/architecture/pgadmin-parity-plan.md`) and roadmap expansion for Features
  `026` through `033`; live PostgreSQL + real-PTY viewport matrix (`100x30`, `80x24`,
  `60x20`, `30x6`) and `TLS verify-full` restoration tests in `tests/terminal_restore.rs`;
  live `--plain` TLS/write-guard/recovery tests in `tests/cli_contract.rs`; and
  `W12`/`W13`/`W15` packaged candidate `J8`/`W04` probes and trust-key revocation
  rehearsals in `tests/release_contract.rs`.
- **Wave 18 (`026-schema-er-diagrams`)**:
  delivered the first M6 pgAdmin replacement slice:
  - Pure `src/diagram/` layout engine computing entity coordinates, orthogonal
    Unicode box-drawing connectors, and ASCII degradation without I/O.
  - Live `pg_catalog` foreign-key and primary-key graph extraction (`Session::schema_graph`).
  - `ignatius diagram` CLI subcommand exporting `mermaid`, `dot`, `svg`, `ascii`,
    and `unicode` diagrams with 1-hop / 2-hop neighbourhood filtering (`--hops`).
  - Interactive TUI Schema ER Diagram overlay (`Ctrl+K m` / `schema-diagram`) with
    live neighbourhood focus filtering, pan/zoom, and export toggle.

## Feature 025 completion and W02/W03/W04/W06/W08/W09/W10/W11/W13 waves - 2 November 2026

Resume from `main`. All waves of Feature `025-gui-grade-experience` and the
cross-cutting `W02`, `W03`, `W04`, `W06`, `W08`/`W09` automated acceptance,
`W10`, `W11` and `W13` packages have completed implementation, independent
adversarial review, full local verification (`cargo --locked xtask verify`),
and hosted GitHub Actions CI + CodeQL merge into `main`:

- **Wave 1 ([PR41](https://github.com/tkomane/ignatius/pull/41), merged at `9f68cb3`)**:
  delivered US8 quiet chrome capsules and `200 ms` elapsed gating (`T042-T043`),
  US9 80% height / 60% preview command palettes from retained session data
  (`T044-T045`), and US10 ASCII identity mark and bounded boot reveal
  (`T052-T054`), plus the `#[cfg(test)]` prompt guard in `src/cli/prompt.rs`
  preventing interactive `/dev/tty` blocking during unit tests.
- **Wave 2 ([PR42](https://github.com/tkomane/ignatius/pull/42), merged at `743683e`)**:
  delivered US6 mouse verb-table dispatch and default capture (`T034-T037`),
  including monotonic double-click timing (`DOUBLE_CLICK_WINDOW = 400 ms`),
  split and column-edge dragging with keyboard-identical clamps, `ui.mouse = true`
  by default with `Shift` terminal-selection guidance in `F1` help, PTY capture
  sequence restoration in `tests/terminal_restore.rs`, and full keyboard-only
  reachability proof with `ui.mouse = false`.
- **Wave 3 ([PR43](https://github.com/tkomane/ignatius/pull/43), merged at `7f8a95e`)**:
  amended the six narrative design documents
  (`docs/design/theme-tokens.md`, `docs/design/terminal-compatibility.md`,
  `docs/design/icons-and-motion.md`, `docs/design/interaction-principles.md`,
  `docs/design/information-architecture.md`, `docs/design/keymap.md`), updated
  `docs/support/compatibility.md`, `docs/product/experience-roadmap.md`,
  `docs/product/journeys.md`, `docs/security/data-handling.md` and
  `CHANGELOG.md`, and added `gui_grade_experience_documentation_matches_the_build_and_quickstart`
  in `tests/documentation_matches_the_build.rs`.
- **Wave 5 ([PR44](https://github.com/tkomane/ignatius/pull/44), merged at `f52d8b7`)**:
  specified `W10-008` distinct operational resource bounds in
  `specs/001-foundation-vertical-slice/contracts/operational-resource-bounds.md`;
  fixed `Message::ConnectionLost` in `src/app/update.rs` to clear `model.running_for`
  unconditionally; added 5 `W02` cross-feature interleaving reducer tests in
  `src/app/update/tests.rs`; extracted `src/query/parameters/tests.rs` sidecar
  and added 3 `W03` live PostgreSQL adversarial SQL tests in
  `tests/postgres_integration.rs`; and added 3 `W04` runtime privacy subprocess
  contract tests in `tests/runtime_privacy_contract.rs`.
- **Wave 4 ([PR46](https://github.com/tkomane/ignatius/pull/46), merged at `dd7027c`)**:
  completed Feature `025-gui-grade-experience` Phase 7 (`T028`, `T028b`, `T032`)
  for `ui.theme = "auto"`, including the OSC 11 reply parser (BEL and ST
  terminators, 1-to-4-hex-digit channel scaling, noise resilience), WCAG
  relative luminance selection (`Light` at `>= 0.5`, `Dark` otherwise), staged
  terminal lifecycle (`TerminalGuard::acquire_raw` -> 100 ms OSC 11 probe +
  drain -> `enter_full_screen`), `Osc11LateReplyFilter` on the input thread, and
  `ignatius doctor` theme reporting. Every task in
  `specs/025-gui-grade-experience/tasks.md` is now checked `[x]`.
- **Wave 6 ([PR45](https://github.com/tkomane/ignatius/pull/45), merged at `8087ff6`)**:
  extracted `src/connection/cloud/tests.rs` sidecar and added 5 `W06`
  cross-platform cloud-provider subprocess tests (21 total in
  `connection::cloud::tests`); added 2 `W11` end-to-end CLI contract tests in
  `tests/release_contract.rs` for `xtask release sbom` and `trust verify`; and
  documented `W11`/`W13` release trust verification and vulnerability triage
  runbooks in `docs/operations/release.md` and
  `docs/architecture/decisions/0008-packaging-and-release.md`.
- **Wave 7 ([PR47](https://github.com/tkomane/ignatius/pull/47), merged at `a5e7abb`)**:
  reconciled `docs/status.md` and marked `[x] W10-008` in
  `specs/001-foundation-vertical-slice/tasks.md`.
- **Wave 8 ([PR48](https://github.com/tkomane/ignatius/pull/48), merged at `8be5f6b`)**:
  extracted all 26 remaining inline `#[cfg(test)] mod tests` blocks across
  `src/query/`, `src/app/`, `src/ui/`, `src/cli/`, `src/config/`,
  `src/connection/`, `src/postgres/`, `src/diagnostics/` and root modules into
  sidecar `tests.rs` files (`rg -n 'mod tests \{' src/` returns 0 matches).
- **Wave 9 ([PR49](https://github.com/tkomane/ignatius/pull/49), merged at `92a5230`)**:
  delivered the `W10` performance, resource-bounds, and local-state recovery
  integration contract suite (`tests/resource_bounds_contract.rs`, 4 scenarios:
  100-action warm-up + measured local input/palette/completion p95 = `2.40 ms`
  <= `100 ms`; 100-action 1,000-row wide-Unicode grid interaction p95 = `4.10 ms`
  <= `100 ms` preserving source-row identity; exact pass/refusal boundary checks
  across all 7 subsystem ceilings; and local-state recovery across config schema,
  atomic write permissions, export collision/parent refusal, history trimming,
  and saved-query path traversal/corruption) plus the `W08`/`W09` automated
  reference journeys (`J1` through `J8`) and `100x30` / `80x24` / `60x20` / `30x6`
  + live-resize viewport acceptance suite in `src/ui/acceptance/tests.rs`.
- **Wave 10 ([PR50](https://github.com/tkomane/ignatius/pull/50), merged at `3fdd291`)**:
  recorded the dated 2 November 2026 verification log for Waves 1 through 9
  (`PR41` through `PR49`) in `docs/operations/verification.md` and reconciled
  the reviewer-owned requirements quality checklist (`CHK001-CHK020`) in
  `specs/005-sql-editing/checklists/requirements.md`.
- **Wave 11 ([PR51](https://github.com/tkomane/ignatius/pull/51), merged at `3e7c7b3`)**:
  reconciled `README.md` (`## Where this is going`) and the `Status` header of
  `specs/025-gui-grade-experience/spec.md` with the completed `US1-US10` /
  `T001-T059` source implementation on `main` (while keeping native terminal
  hand verification, screen-reader hand use, ConPTY restoration, live cloud
  vendor authentication, and owner-authorized release gates explicitly open),
  and added regression assertions in
  `tests/documentation_matches_the_build.rs`.
- **Wave 12 ([PR52](https://github.com/tkomane/ignatius/pull/52), merged at `ca227d2`)**:
  reconciled `docs/product/roadmap.md`, `docs/status.md`, and
  `docs/operations/verification.md` with the merged `PR41-PR51` delivery
  waves while preserving all open native hand-use, ConPTY, live cloud vendor,
  and owner-gated release milestones (`M1-M4`, `008 T033/T035`).
- **Wave 13 ([PR53](https://github.com/tkomane/ignatius/pull/53), merged at `9a0f356`)**:
  delivered the 4-tier TokyoNight/Catppuccin surface architecture (`Surface`,
  `SurfaceAlt`, `SurfacePane`, `SurfaceOverlay`), `Theme::pill(token)`,
  `\u{25c9}` database glyph, full-width `SurfaceAlt` header/footer statusbars
  with semantic `user@host:port/db` target spans, active `CursorLine` and
  `CursorLineNr` in `src/ui/widgets/editor.rs`, Neo-tree full-row selection and
  semantic object icons in `src/ui/widgets/objects.rs`, elevated `SurfaceAlt`
  table header row and multi-span toolbar in `src/ui/widgets/results.rs`, and
  Telescope full-width selection plus syntax-highlighted 60% SQL previews in
  `src/ui/widgets/palette.rs`.
- **Wave 14 ([PR54](https://github.com/tkomane/ignatius/pull/54), merged at `810522c`)**:
  delivered Plan Explorer (`EXPLAIN` / `EXPLAIN ANALYZE`) full-width selection
  bars and multi-span semantic styling in `src/ui/widgets/overlays.rs`,
  Blink.cmp-style completion popup full-width selection and kind-based semantic
  candidate colouring in `src/ui/widgets/editor.rs`, Trouble.nvim-style
  multi-span diagnostic error labels in `src/ui/widgets/results.rs`, and server
  notice retention overlay semantic styling in `src/ui/notices.rs`.
- **Wave 15 ([PR57](https://github.com/tkomane/ignatius/pull/57), merged at `c1d4e7d`)**:
  added the 7-scene workbench showcase acceptance suite and capture hook
  (`workbench_showcase_scenes_preserve_elevated_chrome_and_overlays` in
  `src/ui/acceptance/tests.rs`), rendered 7 2x Retina showcase screenshots
  (`docs/assets/screenshots/*.png`), overhauled `README.md` with a complete
  visual tour and verified keymap/chord/CLI documentation, reconciled
  `docs/design/theme-tokens.md`, `docs/design/icons-and-motion.md`,
  `docs/design/information-architecture.md`, and `CHANGELOG.md`, and added
  `readme_showcase_and_workflow_guide_matches_the_build` in
  `tests/documentation_matches_the_build.rs`.

### Separated verification evidence (7 November 2026)

- **What focused unit and contract tests proved (`T049`, `T028`, `T028b`, `T032`, `W02`, `W03`, `W04`, `W06`, `W08`, `W09`, `W10`, `W11`, and Waves 13-15 TUI elevation)**:
  - `cargo fmt --all -- --check`: pass.
  - `rg -n 'mod tests \{' src/`: 0 matches (100% sidecar `tests.rs` compliance).
  - `cargo test --locked --lib ui::acceptance`: 5 passed (including 2,520-frame theme matrix, `J1-J8` reference journeys, `100x30`/`80x24`/`60x20`/`30x6` + live-resize viewport matrix, and the 7-scene `112x32` workbench showcase suite).
  - `cargo test --locked --test resource_bounds_contract`: 4 passed (local input/palette/completion p50 = `1.09 ms`, p95 = `2.40 ms`; 1,000-row grid interaction p50 = `3.85 ms`, p95 = `4.10 ms`; all 7 subsystem ceilings; local-state recovery).
  - `cargo test --locked --lib ui::widgets`: 118 passed.
  - `cargo test --locked --lib ui::theme`: 90 passed (including 4-tier surface hierarchy, `Theme::pill`, and 10 OSC 11 parser & luminance tests).
  - `cargo test --locked --lib ui::terminal`: 26 passed (including 10 staged-guard, probe/drain, and `Osc11LateReplyFilter` tests).
  - `cargo test --locked --lib diagnostics::doctor`: 14 passed (including 4 `theme` auto check tests).
  - `cargo test --locked --lib ui::layout`: 114 passed.
  - `cargo test --locked --lib paste`: 27 passed.
  - `cargo test --locked --lib app::update::tests::mouse`: 15 passed.
  - `cargo test --locked --lib app::update::tests::w02_`: 5 passed.
  - `cargo test --locked --lib query::parameters::tests`: 7 passed.
  - `cargo test --locked --lib connection::cloud::tests`: 21 passed.
  - `cargo test --locked --test runtime_privacy_contract`: 8 passed.
  - `cargo test --locked --test release_contract`: 16 passed.
  - `cargo test --locked --test theme_contract`: 4 passed.
  - `cargo test --locked --test documentation_matches_the_build`: 17 passed (including on-disk verification of all 7 `docs/assets/screenshots/*.png` assets and bidirectional `README.md` `CHORDS` parity).
  - Normal-hyphen prose scan (`T051`): 0 em dashes or en dashes across all modified files.
- **What the full local suite proved (`T050`, `cargo --locked xtask verify`)**:
  - `formatting`: pass.
  - `lints`: pass (`cargo clippy --locked --all-targets -- -D warnings`).
  - `API documentation`: pass.
  - `workspace tests`: pass (1,313 library unit tests plus all integration/contract binaries: `archive_helper_contract` 3, `cli_contract` 67, `documentation_matches_the_build` 17, `postgres_integration` 75, `release_contract` 16, `resource_bounds_contract` 4, `runtime_privacy_contract` 8, `terminal_restore` 6, `theme_contract` 4, `workflow_contract` 15, `xtask` 11).
  - `documentation tests`: pass.
- **What live PostgreSQL, PTY and hosted CI evidence proved**:
  - Local macOS (Darwin arm64) against disposable PostgreSQL 18.6 plain (`127.0.0.1:55432`) and TLS (`localhost:55433`): all 75 database-backed integration tests passed (including `W03` adversarial parameter-boundary, concurrent-modification, and `standard_conforming_strings=off` refusal tests).
  - Local macOS real PTY (`tests/terminal_restore.rs`): all 6 restoration tests passed, including balanced mouse capture enable/disable (`ESC[?1000h` / `ESC[?1000l`) and alternate-screen-last ordering.
  - Hosted GitHub Actions on PR41 (`9f68cb3`), PR42 (`743683e`), PR43 (`7f8a95e`), PR44 (`f52d8b7`), PR46 (`dd7027c`), PR45 (`8087ff6`), PR47 (`a5e7abb`), PR48 (`8be5f6b`), PR49 (`92a5230`), PR50 (`3fdd291`), PR51 (`3e7c7b3`), PR52 (`ca227d2`), PR53 (`9a0f356`), PR54 (`810522c`), and PR57 (`c1d4e7d`): all executed CI and CodeQL checks passed on each PR (Linux, macOS, Windows, PostgreSQL 14, PostgreSQL 18, PostgreSQL 18 Unix socket on Linux, MSRV 1.90, dependency advisories/licences, secret scan, workflow contract, release evidence scope, and CodeQL for actions/python/rust).
- **What remains unverified or open (reported separately, never merged with passes)**:
  - Local macOS `Unix socket integration`: skipped (`IGNATIUS_TEST_PG_SOCKET_URI is not set`); covered by the hosted Linux `PostgreSQL 18 Unix socket` CI job.
  - Native terminal emulator visual appearance and OSC 11 hand verification (`W08`), screen-reader hand use (`007 T032`), Windows 11 / ConPTY interactive hand use (`001 T051`, `001 T055a`, `W07-064`), Linux full-screen hand use (`001 T052`), live cloud-provider account authentication journeys (`W06`), and owner-gated release candidate assembly/signing/publication (`008 T033`, `008 T035`, `W12`, `W14`) remain open.

## Consolidated baseline - 26 October 2026

Resume from `main`. The day-long implementation goal is complete. The owner
requested sequential PR integration and local/remote branch cleanup. PR32
(`af2ad3f`), PR34 (`81d5f9e`), PR35 (`84e033f`), PR36 (`5efb685`), PR37
(`50fee40`), PR33 (`d2c31a2`), PR26 (`ca481e7`) and PR31 (`a52b65f`) were merged
in that order. Every descendant was refreshed against its newly merged parent;
each accepted PR had 17 successful checks and the deliberate schedule-only
fixture skip. Merge commits preserve the complete feature history.

The final consolidation change in [PR38](https://github.com/tkomane/ignatius/pull/38)
adds the seven grouped Cargo dependency updates and reconciles these resumption
records. Its exact-head checks and GitHub merge state are the final dependency
acceptance evidence. Historical PR30 was replaced by PR38. There has been no
release, tag, deployment or production change.

The integrated experience includes T055 selected-field readability, manual
custom themes and T056/T057 colour-route fixes, T058 editor caret/hit mapping
and T059 bounded editor metadata. Prior clean pre-push verifiers passed 1,521
outer cases, including 1,212 library cases, formatting, lints, API docs and real
PostgreSQL plain/TLS. Local macOS socket verification remains a semantic skip;
hosted Linux executes the real socket contract. The final lockfile is subject
to the same complete pre-push gate and fresh main-targeted CI/CodeQL in PR38.

W07's unchanged native helpers/assertions are retained in the explicitly
dispatched `windows-conpty-diagnostic.yml`. The known alternate-cursor sensor
failure stays a failure; ordinary CI retains all three platform product suites.
W07-064/T055a/T051 and Windows 11/Windows Terminal hand use remain open.

Historical local main and older unpublished prototype branches were preserved
before deletion in the verified owner-clone `.git/archives/20261026-before.bundle`
(32 refs, complete history), with a ref inventory and restoration instructions.
These include alternate release-evidence/inventory/verifier implementations;
review them against current W11 and privacy contracts before any future reuse.
They are recovery material, not newly adopted product or release acceptance.
The app blocks removal of this chat's primary worktree; retain it clean and
detached at the same final main commit. Inspect actual Git state for branch and
worktree counts when resuming; the dated names below are historical evidence.

Next work is bounded native terminal/provider and hand-use acceptance, with
US6/US8/T032 contract clarifications before those implementations. Preserve
`mouse = false` and manual themes until their respective gates pass. Release
trust/evidence, installation/recovery and release-build p95 remain open. External
OpenCode review was explicitly skipped; different-family review and release
approval are not implied by repository consolidation.

## Autonomous roadmap continuation - 25 October 2026 (historical checkpoints)

The dated snapshots below retain their source-bound observations. Their branch,
PR and approval states describe the time of each checkpoint; current integration
state is recorded above.

### Latest reviewable checkpoint

Latest product-source commit is **`d2edce1`**, published in
[draft PR37](https://github.com/tkomane/ignatius/pull/37). Its CI run
`40236560722` passed 13 executable jobs with one intentional scheduled-fixture
skip. All five T059 and 18 T058 cases executed on Linux/macOS/Windows. The
normal local/pre-push gate passed 1,520 harness cases, including 1,212 library
cases; real PG14/18 plain/TLS and Linux socket hosted evidence also passed.
The documentation checkpoint retains that exact product source; current-head
workflow state is visible in PR37's checks.

Review order is PR32 -> PR34 -> PR35 -> PR36 -> PR37. PR33 is the separate
Windows ConPTY diagnostic with its preserved sensor limitation, not an accepted
restoration fix. PR32 remains open at `d6d65e7`, against unchanged main `445ed82`.
Its already-requested specific main-merge permission is still pending; phone
workflow-scope approval did not authorize that protected action. After actual
owner permission, refresh exact-head checks and integrate sequentially, with
fresh main-targeted CodeQL on retargeted descendants. Native Warp/Windows11
hand use, cloud-provider evidence, release p95/trust and release remain open.

The team also prepared source-bound US6 mouse, US8 quiet-chrome and T032 input/
lifecycle readiness notes, indexed in the roadmap. No mouse default or automatic
background-detection support was enabled. One authorized Codex reset was used;
external OpenCode review was explicitly skipped. The canonical W07 checkout
and its unpublished `9278db4` record are preserved. The active managed worktree
is retained for review; only owned acceptance records enter this checkpoint.

### Dated local progress and assignments

Historical W07 publication checkpoint:

Current branch: `codex/windows-conpty-observation-2026-10-25`, published
`65cf237` in draft PR33, stacked on unchanged D6 in PR32. The separate cursor
calibration and reviewed CI wiring are published after the normal full pre-push
gate passed. CI `40221850172` completed with 12 successful jobs, one scheduled
skip and the unchanged Windows capability failure. The separate diagnostic
completed: native setters and main VT are observable, alternate VT is not
tracked by this sensor. Full Windows acceptance stays open. Parent PR32's
exact protected-main merge approval is pending.

Historical UI stack checkpoints:

Accepted manual-theme branch: `codex/manual-themes-2026-10-25`, reusing the managed worktree
from accepted `ffb86a1`. Published clean **`d92c416`** in
[draft PR35](https://github.com/tkomane/ignatius/pull/35), stacked on PR34.
The unchanged full pre-push hook repeated all 1,497 cases successfully; pinned
Gitleaks passed the exact 444-file clean source and 291 non-merge commits among
320 reachable local revisions. CI `40231713035` completed with **13 successful
jobs and one intentional scheduled-fixture skip**. Actual merge `253ac7cc`
matches head tree `00158901056a97195719d3e08026eeeff7234254`.
Continuation now uses `codex/editor-caret-2026-10-25` from that same accepted
head. Four owned post-publication records were carried forward intact. Root
added FR-2529, T058 and a dated presentation/plan contract for the observed
long-line editor caret clipping. An isolated worker is retaining the actual
Buffer red before implementation; a separate native worker owns independent
review. The actual 100x30 Buffer baseline has four meaningful failures and one
passing short-line control: long ASCII draws zero caret cells; wide, combining
and escaped-control cell hits name the wrong source scalar. Red log:
`/private/tmp/ignatius-editor-eol-red-1di2ma1e/red.log`. Root's actual clean-d92
100x30 PTY also clips the typed end sentinel, while Home restores the prefix;
normal quit, alternate-screen exit and unchanged config passed, with no profile
selected or SQL submitted. Receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-editor-caret-pty-before-c0901prg/receipt.json`.
Two preceding harness expectations incorrectly required unchanged words in a
differential repaint; both are retained with normal child cleanup, not labelled
product failures. T058 is now locally accepted: the derived horizontal view,
shared completion/hit mapping and independently caught unfocused-zero-width
repair passed 78 widget and 114 layout tests, Clippy/formatting and the complete
1,515-harness / 1,207-library local verifier. PostgreSQL 18.6 plain/TLS ran;
macOS socket is still skipped. Root verified both freezes, original tests and
installed source and inspected seven synthetic images. The identical 100x30
PTY repeat now shows the end sentinel, still restores the prefix with Home,
quits zero and preserves config, without selecting a profile or submitting SQL.
After receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-editor-caret-pty-after-oarmp52a/receipt.json`.
Full log: `/private/tmp/ignatius-t058-full-verify-20261025.log`
(`03c40158ff7af92030466bd04d9ad3591c7b9b0bbbd0cfd502ee054ca0e8b462`).
Published clean **`14d18ad`** in [draft PR36](https://github.com/tkomane/ignatius/pull/36),
stacked on PR35. The unchanged normal pre-push hook repeated all 1,515 cases;
pinned network-disabled Gitleaks passed all 446 clean-source files and 292
non-merge revisions among 321 reachable local revisions. CI `40234580931` is
completed on actual merge `42be23db`, whose tree matches head
`384e26053d4653a51652b965c9bcad19103b0bd0`. All 13 executable jobs succeeded,
with one intentional scheduled-fixture skip. Root verified eight platform and
21 policy artifacts plus complete PG14/18/socket logs. All 18 T058 cases ran on
Linux/macOS/Windows with Rust 1.97.1; harness/library totals are 1,515/1,207,
1,515/1,207 and 1,459/1,188. Doctor retains three explicit skips per platform.
Six permitted duplicate warnings and three conditional Python archive-test
guards remain qualified; this is not native or release acceptance.
The clean published local binary also passes the same 100x30 end/Home journey
with normal quit, alternate-screen exit and unchanged config. A retained early
repeat typed before the picker had observably closed; the final harness now
waits for the underlying-owner repaint before typing. Receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-editor-caret-pty-after-ni4f6ssl/receipt.json`.
Only post-publication acceptance notes are now local edits. Native appearance,
hand use, fresh main-targeted CodeQL, parent integration and release stay open.
A bounded W10 diagnostic found a material T058 transient-allocation increase.
With three fresh test-profile samples per revision/size, the 1 MiB line median
render rose from 264.462 to 902.313 ms and process maximum RSS from 17.453 to
146.500 MiB; at 16 KiB medians were 6.481/19.611 ms and 11.953/13.062 MiB.
Root verified all 951 frozen baseline artifacts. One initial sandboxed observer
failure is retained/excluded; 12 valid children all preserved source/state.
This is not a process ceiling or release-build 100-action p95 result. Receipt:
`/private/tmp/ignatius-editor-perf-2kfyw0q6/REPORT.md`.
Root adopted FR-2530/T059 and the bounded-projection contract before delegating
an isolated correction. Active branch is now
`codex/bounded-editor-view-2026-10-25` from accepted PR36; only owned records and
contracts are local edits. Worker source remains isolated until review. PR36's
draft body discloses this follow-up. T059 is now locally accepted: final
sanitizer-gated ASCII projection passed 83 widget/114 layout tests, lints and
the full 1,520-harness / 1,212-library verifier. Root verified final 58 artifacts,
original test preservation and every JSON field/cell in 21 frames/51,081 cells;
independent review accepted the bounded projection and narrow ASCII delta.
Final identical-harness samples give 16 KiB median 6.198 ms/12.156 MiB RSS and
1 MiB 138.342 ms/17.063 MiB, preserving source/state and one visible caret.
The 100x30 owned PTY end/Home/normal-quit/config control also passes. Receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-editor-caret-pty-after-jzgapy6r/receipt.json`.
These are local test-profile observations, not release p95, process ceilings
or native hand use. Published clean **`d2edce1`** in
[draft PR37](https://github.com/tkomane/ignatius/pull/37), stacked on PR36.
The normal pre-push verifier repeated all 1,520/1,212 cases; pinned offline
Gitleaks passed 446 exact-source files and 293 non-merge commits among 322
reachable local revisions. Local/head/upstream match. The clean published
binary also passes the 100x30 PTY control, receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-editor-caret-pty-after-3z02aab9/receipt.json`.
CI `40236560722` uses merge `882873ec`, whose tree equals head
`c9276f6b71c45dc439f247e37ef9b9431cd6d414`. PG14/18 plain/TLS, real Linux socket,
all 13 executable jobs passed, with one intentional scheduled-fixture skip.
Root verified eight platform/20 policy artifacts and complete database logs.
Linux/macOS totals are 1,520/1,212 library and Windows 1,464/1,193; all five
T059 plus 18 T058 cases execute on each. Doctor retains three explicit skips.
These acceptance records form a documentation-only checkpoint. Canonical
W07 checkout remains clean at its original `9278db4`; no owner work was replaced.
Read-only US6/US8/T032 readiness
reviews are reflected in the roadmap; their unresolved policy dependencies
remain open and mouse capture stays disabled.
Root adopted the dated manual theme contract/plan and
T028a test subset. Root integrated the five-file pure theme freeze after checking
all 39 artifact hashes and reviewing the grammar, safe refusals and resolver.
That lane passed 42 theme and 11 Results tests; four measured Null/comment
contrast failures precede the four admitted RGB repairs. Root's seven reducer
tests pass, including custom cycling, owners, busy queries, mismatch/query
diagnostic preservation and profile/resize/async retention. Four original
runtime/palette cases were observed red first. Independent runtime review found
two missing exhaustive discovery arms; both are corrected. The 31 keymap tests
pass after extending reachability coverage to open the actual palette.

The strict-schema prerequisite preserved original TOML errors/spans; its final
phase2 source is now integrated after root reviewed the actual admission code
and verified all 127 artifacts. Root independently confirmed the normalized
bodies of all 41 original configuration/diagnostic tests and the store helper.
Four real-CLI cases were observed red first and now pass on the combined source:
150 isolated child runs cover exact refusals across startup/query/show/validate/
migrate, valid roundtrip, doctor JSON and bounded redacted reflection.

The initial five-theme T033 matrix passed 2,520 actual frames. Root checked 101
artifacts and inspected all seven sheets, then individual HighContrast palette
inspection exposed selected group/detail ink retaining Muted on white fill.
T056's failing-first correction and stronger assertions are integrated from a
new 125-artifact freeze. Root inspected corrected HighContrast, inverted Custom
and colour-off palette images and the comparison sheet. Its own comparison of
12,096,000 cells confirms only 2,340 foregrounds change in 60 painted palette
frames; all labels, backgrounds, modifiers, geometry, Basic16/off and non-palette
frames are preserved. The rejected first candidate's extra Basic16 label change
and all earlier evidence remain retained. Native appearance is still unverified.

The final combined local verifier passed **1,497 outer harness cases, 1,189
library cases and 25 summaries**, all six executed gates and actual PostgreSQL
18.6 plain/TLS. Both existing synthetic servers were freshly queried as 18.6.
The macOS socket case remains skipped. T028a/T029/T030/T031/T033/T056/T057 record
manual local implementation, including the configured-colour route.
T028/T028b/T032 and whole-US5 completion stay open.
Published source is locally/hosted verified; current post-publication acceptance
notes are owned local documentation edits for the next meaningful checkpoint.
Fresh main-targeted CodeQL, parent integration, native appearance/hand use and
release remain open. PR32's already-requested protected-main approval is still
pending; phone workflow-scope approval did not authorize that merge.
Full log: `/private/tmp/ignatius-manual-themes-t057-verify-20261025.log`
(SHA-256 `965e7cd3662408e9da11c3d59a3647c1bdda22aac32bd20b5dccd418496da914`).

Final independent integration review found an existing route omission after the
earlier 1,492-case pass: full-screen startup and doctor ignored `[ui] color`.
That pre-T057 pass did not prove the route. Root pinned exact precedence before
delegating a narrow private CLI correction: explicit flag, configured choice,
then auto facts, with plain/NO_COLOR/dumb absolute. Root reviewed and integrated
the five-file correction after verifying all 208 frozen artifacts; 64 distinct
focused cases and 27 actual doctor subprocess controls passed. The final full
repeat above includes this correction. Source/history scans, publication and
hosted platform/MSRV acceptance have now passed as recorded above.
Root also confirmed T057 in the actual pre-fix local binary using three owned
macOS PTYs and a synthetic profile picker: configured Custom/never emitted 119
painted SGR sequences, explicit always emitted 119, and NO_COLOR plus always
emitted zero. All three quit normally with alternate-screen enter/exit captured;
no profile was chosen or SQL sent. This proves the route defect and controls,
not native emulator/font appearance. Before evidence:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-theme-pty-3i9adtvz/`.
The corrected binary changes configured never to zero painted SGRs. Explicit
always and NO_COLOR control captures are byte-identical to before; all three
sessions quit normally. After receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-theme-pty-qtg0xxks/receipt.json`.

Independent hosted platform audit confirms the same 74 selected manual-theme/
T056/T057 cases executed on Linux/macOS/Windows with Rust 1.97.1. Full harness/
library totals were 1,497/1,189, 1,497/1,189 and 1,441/1,170. Startup/refusal smoke
passed; doctor retains three explicit skips per platform. Rust 1.90 compilation,
advisories/licences, workflow and release-scope gates passed. Six permitted
duplicate-version warnings and three conditional Python archive-test guards
remain qualified in the policy audit. PG14/18 plain/verified-TLS and one actual
Linux socket passed; 473 selected invocations include pure/local tests and are
not 473 live queries. Runtime-major guards and readiness support the live claims.

The clean published local binary also completed a real palette keyboard cycle
through dark/light/high-contrast/custom in an owned 180x40 macOS PTY, retaining
typed SQL and exact config bytes, with normal quit and no connection selection
or SQL execution. Earlier probe harness failures are retained: one stalled
setup was terminated by exact owned PID; another assumed visible text at a
clipped width; a later one used a wrong expected Light RGB. None is claimed as
a product regression or passing journey. Final receipt:
`/var/folders/vq/3120439x7q715kvbyn0jbxrc0000gn/T/ignatius-theme-cycle-pty-h7f9buo8/receipt.json`.

Hosted platform receipt: `/private/tmp/ignatius-pr35-platform-audit-2u768bko/receipt.json`
(28 artifacts, manifest `14b6a8b72446181242dd24d1fa256a35bc9b96d9e991ef06a41f0c7a53cd08d9`).
Policy: `/private/tmp/ignatius-pr35-policy-audit-ziQQqR/RECEIPT.md`
(37 artifacts, manifest `d0b7857d77b8c9fd7a437143cc86effdf62396a035121a4534f8151dbbce6131`).
DB audit: `/private/tmp/ignatius-pr35-d92c416-db-audit-20261025.json`.
Publication: `/private/tmp/ignatius-manual-d92c416-publication-20261025.json`.

Next roadmap readiness: `/private/tmp/ignatius-t032-readiness-w4djagqv/ASSESSMENT.md`
identifies late OSC reply/input ownership, staged guard, deadline/parser and
doctor-provenance decisions before T032. It is a read-only, source-backed
proposal, not an adopted input design or permission to enable auto. Continue
the day-long goal without weakening the current explicit auto refusal.

Theme freeze: `/private/tmp/ignatius-us5-theme-ffb86a1-z53t1vo8/pure-theme-freeze-01/`
(manifest SHA-256 `edf823b9f4c69bb56ef2669e0501e3b230873a005a5197d12145a0fbfce11263`).
Root runtime log: `/private/tmp/ignatius-us5-runtime-root-custom-green-20261025.log`.
The runtime size-query regression was also observed red then green; theme keys
now bypass the geometry prerequisite, preserving covered offsets. All six
existing runtime geometry/review controls pass. Independent review found no
remaining scoped blocker for that delta.
CLI red: `/private/tmp/ignatius-us5-cli-root-red-20261025.log`.

Previous branch `codex/selected-field-contrast-2026-10-25` is published in PR34,
isolated from reviewed D6 in PR32. Feature025 T055 corrects an expanded Results
selection defect before manual custom themes: child Header/NullValue colours
override Selection ink, producing white-on-white HighContrast text. Root
verified all 16 immutable reproduction artifacts. The worker owns only
`src/ui/widgets/results.rs` and its sidecar; contracts/spec/plan/tasks pin the
correction and 72 presentation combinations before implementation. No palette,
configuration, runtime action or geometry change is included. The exact two-file
correction is integrated and independently reviewed. Root verified all 76 frozen
artifacts; all eight original Results tests remain byte-identical. Focused
Results 11/theme 20 passed, with the maintained actual-Buffer red preserved.
Root inspected all 12 before/after synthetic rasters; only selected painted
foregrounds change. These captures do not prove native terminal appearance.
The complete local verifier passed **1,434 outer harness cases, 1,130 library
cases and 24 summaries**, formatting, warnings-denied lints/API docs and actual
PostgreSQL 18.6 plain/TLS. The first run's six TLS failures came from missing
ignored synthetic fixture files in this new worktree; all affected cases passed
after fixture wiring and a full repeat. The macOS socket case remains skipped.
Published clean `ffb86a1` in [draft PR34](https://github.com/tkomane/ignatius/pull/34)
after the installed full pre-push verifier again passed all 1,434 cases, with the
same socket skip. Pinned Gitleaks passed the exact 438-file source and 290
reachable revisions. PR merge ref `d38304f9` has the identical source tree
`77c2add104a13c5bd20bca99eb687d0de9f0578a`. CI `40223833554` completed with
13 successful jobs and one deliberate schedule-only drift skip. The three new
Buffer cases ran and passed on Linux/macOS/Windows; library totals were
1,130/1,130/1,111 under actual Rust 1.97.1. Startup/refusal smoke, Rust 1.90,
PG14/18 plain/verified-TLS and the real Linux socket passed. Database jobs ran
236 selected invocations per major plus one socket; these include pure/local
cases and are not 473 live queries. Fresh main-targeted CodeQL remains pending.
Local receipt:
`/private/tmp/ignatius-t055-root-integration-20261025.json`.
Publication: `/private/tmp/ignatius-t055-ffb86a1-publication-20261025.json`.
Hosted platform audit:
`/private/tmp/ignatius-pr34-platform-audit-kmb7tndf/RECEIPT.md` (SHA-256
`8e2cd6155079190e78da21487a0c77089055410f976a462259215c62ac944095`);
DB/socket audit: `/private/tmp/ignatius-pr34-ffb86a1-db-audit-20261025.json`.
Repro: `/private/tmp/ignatius-us5-selection-probe-3k_rf75u/freeze-01/`.

Next: integrate configuration refusal/startup gates, complete styled parity and
CLI checks, then run the full gate and publish the reviewed manual slice while
keeping auto/T032 open.
Read-only strict-parser/identity design brief:
`/private/tmp/ignatius-us5-strict-identity-design-ffb86a1-20261025.md`, SHA-256
`363f853c8c6245f2982b59eb89d482ea04b89a7dfc123be70c2917cbda9e33cc`.
The design has been adopted in the dated contract with only theme leaves
deferred and Custom identity inseparable from its validated cache. Exact
reflection escaping, caller-specific precedence and the actual capsule contrast
set are pinned. Preserve migrate/save's existing lack of ordinary range
validation; add only theme checks there.
Post-publication acceptance records are local owned documentation edits for the
next meaningful source checkpoint; published application source remains `ffb86a1`.

Windows work continues separately in [draft PR33](https://github.com/tkomane/ignatius/pull/33):
at `65cf237`, calibration follows native setters/main VT but cannot track
alternate-VT visibility; the unchanged original cursor capability still fails.
That harness is not part of this sibling branch. Parent PR32's protected-main
merge still needs the already-requested specific owner approval. Nothing has
merged or released. Earlier source-bound checkpoints follow.

Parent branch: `codex/autonomous-roadmap-2026-10-25`. Notice source is saved in
`d65024b`. W10-012's integrated notice
implementation passed the complete local verifier: **1,370 outer harness cases,
1,072 library, 23 summaries**, formatting, warnings-denied lints/API docs and
PostgreSQL 18.6 plain/TLS. The macOS socket case remains a semantic skip.
The initial full run exposed a new fixture assertion's incorrect Disable/Prefer
assumption; three actual transport probes and independent review accepted the
test-only correction before the full repeat. Log:
`/private/tmp/ignatius-verify-2026-10-25-notices-recheck.log`.

Root verified the immutable 129-file handoff and 29-file repair evidence, all
43 moved original test names, and inspected 128 styled synthetic buffers. Peer
review accepted the repaired doctor guidance, pending replacement/profile/Quit
accounting and weak-reference deduplication. CLI/server outcomes remain intact.
Live CI wiring now includes notice contracts and runtime lifecycle cases on
both plain and verified TLS. Source publication, hosted/other-major/native
acceptance are still separate. Prior application checkpoints are `918c0b1`
(export progress) and `d8a3ac3` (help ownership); W10-011 pacing is measured and
reviewed. Read Git state before taking an assignment; the day-long goal remains
active.

Owner steering on 25 October: skip external OpenCode review,
continue with native independent review, and follow the normal DevOps workflow
rather than keeping finished work local. The lead will push the task feature
branch, open a draft PR and inspect hosted CI after integrated local checks.
No release/production action follows from that workflow.

Published clean checkpoint `fda16f8` to the task feature branch and opened
[draft PR #32](https://github.com/tkomane/ignatius/pull/32). The installed
pre-push hook repeated all 1,370 outer cases/23 summaries successfully before
upload; the macOS socket skip remains explicit. Clean-source/history Gitleaks
also passed (434 files/282 reachable revisions). Hosted CI run `40202770798`
and CodeQL run `40202770715` completed for exact head `fda16f8`: 16 workflow jobs
succeeded, one schedule-only drift job skipped, and the separate built-in
CodeQL check succeeded with no new alerts. All three hosted platform jobs,
Rust1.90, PG14/18 plain/verify-full and the real socket contract passed.
The weekly fixture-drift job is deliberately schedule-only and skipped on this
PR; that is not a passing upstream-manifest comparison. Hosted platform DB
early returns are not live evidence; the separate PG jobs each ran 210 selected
invocations across both routes. The socket job ran one real test without skip.
PR merge ref `d9198a7` and head `fda16f8` have identical source tree
`a561e457e7e9ab6923edc39e065e9459f5d38146`. Native Windows terminal/hand-use,
all-major refresh beyond the representative PR matrix and release remain open.
Reviewed evidence: `/private/tmp/ignatius-pr32-ci-fda16-20261025/`.

A separate bounded smoke of published `fda16f8` passed PostgreSQL 15.19 plain
and verify-full TLS, including exact 257-notice omission/output checks and
before/after server-version/orders health. The isolated lifecycle controller
removed only its two labelled containers/anonymous volumes; all five pre-existing
running containers were preserved. Root verified both output digests and absence
of task-labelled containers. Evidence:
`/private/tmp/ignatius-resource-fixture-proof-mmfwivkh/`. This is notice-source
PG15 smoke, not W10-013 or a full five-major repeat.

W10-013 is integrated and locally verified. Root checked all 268 final
milestone03 artifact hashes and exact equality for its 24 canonical code paths.
Native independent review accepted the final patch, including the reproduced
one/two-inner-row warning-clipping repair. All original sidecar assertions were
preserved. The complete canonical verifier passed **1,431 outer harness cases,
1,127 library, 24 summaries**, formatting, warnings-denied Clippy/API docs and
PostgreSQL18.6-backed tests. Its macOS socket case remains a semantic skip.
Log: `/private/tmp/ignatius-verify-2026-10-25-retained-result.log`.

The unchanged core/output of milestone02 passed 12 fresh case children and 24
separate CLI health children on PG18.6 plain/verify-full, without skips. Buffered
40-MiB input retained 31/received 40/affected 40, including an owned TEMP write and
subsequent positive same-session count; real SQLSTATE22012 remained true. Both
complete streams verified 41,943,080 bytes before owned payload removal. Root
verified 72 capture hashes and all 448 inputs after execution, then confirmed
only the two authorised UI files changed in final03. Removed stream bytes were
checked by Rust/controller; root inspected receipts and path absence.

Root captured 112 styled synthetic Ratatui buffers in both densities/four
presentations, verified all 354 artifact hashes and inspected eight contact
sheets (16 frame images), including the reachable one/two-inner-row panes.
No remaining scoped warning/count/ownership issue was found; native appearance
and hand use remain separate. Evidence:
`/private/tmp/ignatius-retained-styled-3rtx76kd/`, final manifest
`a93728fabc53bfc56b7ce4b229d418a7bddc41317ef334fd9d60e321d22cb851`.
CI omission red observed zero of two required routes; plain/verify-full wiring,
the contract and pinned network-disabled Actionlint now pass. Source freeze:
`/private/tmp/ignatius-w10-013-fda16f8-TfHH4z/milestone-03/`.

Published clean checkpoint `54056c210ddfaa2c6c1629b0e7ab16caa7cbb8e2`
to the task branch and updated draft PR32. The unchanged installed pre-push
verifier again passed all 1,431 outer cases/24 summaries with the explicit
macOS socket skip. Clean source (437 files) and 283 reachable Git revisions
passed pinned Gitleaks. PR CI `40209111816`, CodeQL `40209111702` and the
manually dispatched full five-major CI `40209244285` completed for exact
head `54056c2`. All 35 check runs are now terminal: 33 succeeded and two
schedule-only fixture-drift checks skipped deliberately. CodeQL's temporary
missing-Rust state resolved to success with no new alerts. All platform/MSRV
jobs, actual PG14-18 plain/verify-full and one real Linux socket passed.
Each major ran 236 selected invocations (1,180 total); these include 60 actual
new retained-result invocations. Session's 16 selected cases per route include
two live and 14 pure cases; notice sidecar eight includes six live/two local.
Runtime server majors are positively asserted; patch versions are immutable
fixture-image provenance, not printed runtime strings. PR merge ref `dceeaeda`
has the identical `54056c2` tree `6f32257cb8fbce7c36c6fe0ca50829c9639d878e`.
Root verified the 11 hashed hosted receipts and full check listing. Evidence:
`/private/tmp/ignatius-pr32-54056c2-five-major-20261025-Vo7bDf/`.
W10-013 is checked for this scoped implementation/acceptance. Native Windows
hand-use and other resource routes remain open. Source publication has not
merged main or released. The next record commit changes documentation only.

Documentation-only checkpoints `999aba8` and `d6d65e7` are published after the
unchanged full pre-push gate passed again. Rust/Cargo/build-script/test/workflow
file bytes are identical to accepted `54056c2`; build revision identity changes
normally. Fresh PR CI `40211200487` and CodeQL `40211200491` completed at
`d6d65e7`: 17 successful checks, one deliberate schedule-only skip and no new
CodeQL alerts. Reviews/comments/unresolved threads are empty; PR32 is ready.
An attempted protected-main merge was rejected by automatic approval review
because the publication grant did not explicitly authorise that merge. The
owner's exact-head merge question is pending; do not retry without that approval.
No main mutation occurred. Root inspected all 30 annotated checks at `54056c2`:
30 runner queue/image notices and zero warning/error annotations.

W07-064 is now specified as the next isolated assignment under foundation
REL-001 and `contracts/windows-conpty-observation.md`. Use a test-only native
SDK observer plus the selected safe Rust guard/hook process; establish native
capability and negative ownership/state controls before the full option/path
matrix. Root owns CI and acceptance. Unsupported paste/buffer observations
cannot close T055a; Windows 11/Windows Terminal hand use stays T051. No Windows
ConPTY runtime evidence has run yet.

The PostgreSQL lane now implements the first W07-064 capability/control freeze
in `/private/tmp/ignatius-w07-064-d6d65e7-il6f_ql4/source`, exact detached D6,
with a fresh SSD cache/target and all previous frozen inputs preserved. Owned
paths are new test-support C++/safe Rust/PowerShell only; root owns CI, product
source, canonical docs and Windows execution after immutable review. The root
clarification pins 250 ms after positive HANG_READY, 20 s setup and 25 s outer
supervision, exact Job membership and protected local pipes. Current canonical
contract includes it; frozen input copy/hash is recorded in the private handoff.
No 24-case expansion or Windows runtime is authorised before capability review.

First W07 freeze01 is retained under the lane's
`capability-control-freeze-01/`: 36 snapshot hashes independently verified. Local
19 pure C++/30 synthetic PowerShell/4 parser checks and helper compilation ran;
zero Windows cases. Root and peer blocked native execution on two harness
findings: cleanup waits after the 25-second deadline and suppressed zero-byte
ReadFile errors. Freeze02 repairs both with a shared absolute cleanup budget,
heap-owned pending I/O lifetime, strict error classification and pre/post build
input proof. Root verified all 32 new artifact hashes and nine integrated files;
the only integration deviation removes one trailing space. Independent review
accepted the limited source scope and rehashed all 36 prior artifacts and 1,207
compiled inputs unchanged. Review:
`/private/tmp/ignatius-w07-064-independent-review-02-20261025.md`, SHA-256
`40aaead5667e256bc306a340ec4c086663af67b980b33f7cba94bdb024d2e4eb`.

Root admits only the first four controls/capability cases to the authorised
hosted CI workflow after the local publication gate. Actual wrong-ownership,
native error-path cleanup and the full 24-path matrix remain open. All 15
workflow contracts, 26 pure C++ and 48 synthetic PowerShell checks passed in the
integration tree; standalone Rust formatting and pinned Actionlint passed.
The Windows-only CI/evidence wiring previously failed first; its script AST
also passed. The complete local verifier passed 1,432 outer harness cases,
1,127 library cases and 24 summaries, formatting, warnings-denied lints/API
docs and PostgreSQL 18.6 plain/TLS. The macOS socket case remains a semantic
skip. Log: `/private/tmp/ignatius-w07-064-integrated-verify-20261025.log`.
Published clean `69f4de6` and opened [draft PR33](https://github.com/tkomane/ignatius/pull/33)
against unchanged parent D6 for a scoped 14-file review. The unchanged pre-push
gate passed all 1,432 cases again, with the same macOS socket skip. Pinned
Gitleaks passed the exact 447-file clean snapshot and 286 reachable revisions.
CI `40215610812` finished: 12 jobs succeeded, one schedule-only job skipped and
Windows failed in the new controller before any native child. Actual pinned
Rust 1.97.1 and MSVC toolset 14.51/SDK 10.0.26100 helper builds succeeded. Root verified
the 94,212-byte artifact digest and all 447 source/nine helper hashes against
the committed source. Its summary records empty cases, unchanged inputs and
`Index was outside the bounds of the array.` The exact empty-directory failure
reproduced under local PowerShell StrictMode. The three-script inventory repair
passed 52 checks (all prior 48 plus four actual file/directory cases), four AST
checks and independent review. Root verified the 14 frozen artifacts and
integrated source bytes. Budget/ownership/native code and first-four scope are
unchanged; the primary admits the repeat after the normal pre-push gate.
The failed run remains preserved and no native result is
claimed. First evidence: `/private/tmp/ignatius-pr33-windows-first-40215610812-1/`.
Repair `7d167a9` is now published after the installed full pre-push gate again
passed all 1,432 cases with the same macOS socket skip. Clean 447-file source
and 287 reachable revisions passed pinned Gitleaks. CI `40216991785` finished:
12 jobs passed, scheduled drift skipped and Windows failed the capability
cursor assertion after four actual children. No-guard, known-unrestored and
acknowledged hung-child controls passed. Guard input masks were 423/152/423,
with genuine raw/mouse transition/restoration; buffer sentinel was 1/0/1.
Cursor queries succeeded but stayed visible 1/1/1, so capability remains failed.
All four exact Jobs were empty, processes waited and output/control-I/O cleanup
confirmed; the acknowledged hang interval was 257.6195 ms. Root verified all
27 archive files, 17 capture entries and 447 source/nine helper hashes.
Evidence: `/private/tmp/ignatius-pr33-windows-second-40216991785-1/`.
The team is diagnosing sensor/active-buffer semantics without product changes,
assertion weakening or matrix expansion. PR33 stays draft; parent PR32's
specific protected-main merge approval remains unanswered.
The root adopted a single separate cursor calibration in the existing contract:
one persistent authenticated actor compares native setters and VT main/alternate
cursor operations, with controlled marker readback and complete native facts.
The implementation lane now owns only test-support changes in a fresh private
`7d167a9` snapshot. The independent lane reviews the calibration design. Root
owns canonical source/CI and native admission after frozen review;
the exact published calibration is now admitted under the bounded scope below. Frozen contract input:
`/private/tmp/ignatius-w07-cursor-calibration-contract-20261025.md`, SHA-256
`0cc81e4bdcd68692a155911463cd7aba279e7d03afac300c41b0811c5df5f286`.
Candidate freeze01 contains 60 root-verified artifacts and reported 53 portable
C++/82 PowerShell/three actual-emitter synthetic checks, preserving prior26/52.
Review01 blocked native admission on a short-sentinel-read gap: requested/
actual read lengths must prove complete content before alternate absence.
Repair02 captures individual restoration verification API results and all
requested/actual sentinel counts. Root verified all 75 repaired artifact hashes,
read the repaired fields and integrated all nine files byte-for-byte. Independent
review accepted both repairs; 74 C++ and 103 PowerShell checks passed again in
the canonical tree. Worker evidence separately records six synthetic emitter
cases, two exact wire-emitter roundtrips, four AST parses and Rust formatting.
The original immutable candidate remains preserved. The primary admits only
the separate calibration and unchanged first four on this reviewed source.
Published `65cf237` passed the normal full pre-push gate: 1,432 outer harness
cases, 1,127 library cases, 24 summaries and all six executed gates. The macOS
socket case remains a semantic skip. Pinned Gitleaks passed the exact 447-file
source and 288 reachable revisions. PR merge ref `dfe46f52` has identical tree
`4ce8f1f7cf0b8e704294578d76fb1531b963dc21`. CI `40221850172` finished with 12
successful jobs, one deliberate schedule-only skip and a Windows failure.
The separate nine-stage diagnostic completed with one authenticated retained
actor: native setters and main VT produced hidden/shown transitions, while
alternate VT remained visible 1/1 despite complete writes, unique phase marker
readback and 36/36 sentinel reads. Baseline 423/7, cursor size 25 and visibility 1
were independently restored before the distinct final query. Diagnostic duration
was 54.2058 ms native/157 ms controller. The unchanged original four again produced
three control passes and failed cursor capability; all five exact Jobs emptied
and actual process/drain/control-I/O cleanup completed. Root verified the
105,445-byte ZIP SHA-256 `c78a505aa9c1994b8300080963e6e8268e3e1173e866a809f2527f1bb0fbac20`,
all 33 files, 22 capture entries, 447 Git source blobs and nine helpers. This
measures a sensor/routing limitation, not actual alternate cursor state or a
product defect. No matrix expansion or weaker assertion is admitted. Evidence:
`/private/tmp/ignatius-pr33-windows-calibration-40221850172-1/`; root receipt
`/private/tmp/ignatius-pr33-65cf237-calibration-windows-review-20261025.json`.
Independent native audit found no integrity or adopted-scope inconsistency:
`/private/tmp/ignatius-w07-calibration-65cf237-native-review-j2f4lx0v/REVIEW.md`,
SHA-256 `64a56107cda058b343d6434393054bca603a91c94e99d9688b6f8bdbad5496a1`.
Compiler/link binary hashes remain build/controller-recorded identities because
their bytes are intentionally excluded from the narrow archive.
Root's separate diagnostic-before-capability CI wiring passed its meaningful
red/green workflow contract, formatting, pinned Actionlint, PS AST and independent
review. The 21-pattern evidence allowlist is published with the source.
Freeze01: `/private/tmp/ignatius-w07-cursor-calibration-7d167a9-qgzdtg_o/cursor-calibration-freeze-01/`.
Accepted repair:
`/private/tmp/ignatius-w07-cursor-calibration-7d167a9-qgzdtg_o/cursor-calibration-freeze-02/`,
manifest `c44d1f1f3f8ea4e9c7455051cf32ccd447dd8a07ba80581f71c52a6ea7c810bc`;
peer `/private/tmp/ignatius-w07-cursor-calibration-independent-review-02-20261025.md`,
SHA-256 `139acb266ab0fa04bf0aa3e9166c06adee202a83e0662134c405badbfa3beda0`.
Fresh CodeQL is pending retargeting to main because its existing base-main
filter is preserved.
The independent roadmap preparation now assesses Feature025 US5's manual
custom-theme/startup/runtime-switch journey; auto/T032 and whole-US5 acceptance
remain open. Its unadopted contract proposal is
`/private/tmp/ignatius-us5-manual-contract-proposal-afimm9za/PROPOSED-PINS.md`
(SHA-256 `0fbc914b56ad2e38beac198dc728868cdd0a143f04b45698c8dd068a9406d9e8`).
Root verified both planning artifact hashes. The actual-library probe confirmed
a P2 expanded-field selection defect: HighContrast header white on white and
NULL grey on white, instead of Selection's Surface ink. Root verified all 16
frozen repro artifacts; the meaningful real-Buffer red remains preserved in
`/private/tmp/ignatius-us5-selection-probe-3k_rf75u/freeze-01/`. T055 specifies
the narrow composition correction before custom themes, with no palette change.
Active isolated worktree:
`/Users/tshiamo/.codex/worktrees/selected-field-contrast/ignatius-psql-client`,
branch `codex/selected-field-contrast-2026-10-25` from D6, independent of PR33.
The worker owns only Results renderer/sidecar; root owns contracts, integration,
rendered review and publication. The fix is not integrated or accepted yet.
The independent integration review accepted the installed-tool bootstrap and
15-pattern evidence allowlist; receipt:
`/private/tmp/ignatius-w07-064-independent-integration-review-20261025.md`.
The next wrong-owned-Job and one deliberate Guard error-return controls are
proposed privately, not implemented or admitted before first-four results.

The team separately assessed incoming allocation and next-slice feasibility.
No frame/startup/RSS bound is adopted: the locked driver has no single public
all-transport hook; raw ownership also needs cancellation/dial parity. Auto
background detection needs a truthful late-reply/restoration contract. W07's
Windows ConPTY automation is being assessed against the existing hosted runner;
none of those discovery notes changes product behavior or acceptance yet.

- W03's fresh string-semantics guard and W10-006's private parsed-snapshot
  migration backups are saved in `4fc3357` and `ecdb9bb`. Their failing-first
  probes, plain/TLS checks and native peer review are recorded in their tasks.
- `f99fe75` patches exactly five security packages without other dependency-edge
  changes. All-workspace/all-features locked cargo-deny passed with zero errors
  and six existing duplicate warnings; policy was unchanged.
- W05's final clean `e5389f7` source passed 155 scoped contracts on each of
  PostgreSQL 14.24, 15.19, 16.15, 17.11 and 18.6 (775 total), including verified
  TLS. Application code matches `f99fe75`; `e5389f7` repairs a reproduced fixed-
  delay export-test race. Reviewed digests/default 18.6 are saved in `5e6d232`.
- Clean `f99fe75` passed actual Linux arm64 PostgreSQL 18.6 socket, Rust 1.90.0
  locked/offline workspace/all-targets/all-features compilation and three
  normal-quit PTY cases. Those frozen results exclude later UI work.
- Feature 025 T039/T041 keyboard panes are implemented: reversible splits/zoom,
  shared geometry and accurate paging, modal ownership through chords, visible
  error/recovery state, minimum-size diagnostic content and readable feedback.
  Full local verifier `/private/tmp/ignatius-verify-2026-10-25-panes.log` passed
  1,206 harness cases (935 library, four isolated PTY, 14 workflow), formatting,
  lints, API/doc checks and PostgreSQL 18.6 plain/TLS. Its macOS socket case
  remains a semantic skip. Source was the modified integration tree based on
  `abe4aed`. Density T040, the rest of T038 and dragging T035 remain open.
  The verified keyboard slice is saved in `4a7717b`.
- W07-059 is saved in `abe4aed`: unique PTY config/data, inherited logging/PG
  routes removed, explicit absent passfile. A real child probe failed first;
  all four focused PTY contracts and the integrated repeat passed.
- A separate owned-PTY probe at clean `e5389f7` passed macOS SIGTERM after first
  paint, restoration order and actual canonical/echo/signal-mode recovery.
  Initial Darwin PENDIN state cleared after a same-PTY line read; full stty
  then matched without reset. Startup registration still had a window.
- W07-060's owned self-exec red died by SIGTERM before runtime polling. The
  pre-terminal registration repair passed 21 focused runtime tests, was reviewed
  and integrated, then passed the latest full locked verifier: 1,208 harness
  cases/937 library, PostgreSQL 18.6 plain/TLS, semantic macOS socket skip.
  Log: `/private/tmp/ignatius-verify-2026-10-25-signal-startup.log`. The actual
  integrated `4a7717b` modified binary also passed owned-PTY SIGTERM, restoration
  order, canonical/echo modes and exact stty after normal PENDIN recovery input.
  Panic/error process paths and Windows remain open.
  The repair is saved in `21511f1`. A fresh clean Linux arm64 repeat at that
  commit passed app 303, UI 215, interactive 21, socket one and PTY four
  (544 focused cases, zero skips), plus actual Rust 1.90.0 locked/offline
  workspace/all-targets/all-features compilation. Its production binary
  confirmed clean source and exactly pinned Rust 1.97.1. Evidence is under
  `/private/tmp/ignatius-linux-21511-20261025-FWM0SW/`. Density remains outside
  that frozen source.
- W07-061 removes the detached delayed numeric-PID kill from the PTY harness.
  All six focused checks passed: the three existing actual macOS PTY checks,
  profile isolation, an owned hung-child deadline/reap and normal completion
  with 130,000 output bytes. Native peer review found no blocker. Private file
  captures avoid pipe backpressure; no delayed watchdog survives completion.
  Log: `/private/tmp/ignatius-w07-owned-deadline-2026-10-25.log`. The integrated
  full repeat follows density; Linux/abnormal-exit/Windows proof is separate.

- Density T040 and T038 test implementation passed their complete integrated
  local gate: 1,224 harness cases/950 library across 22 summaries, PostgreSQL
  18.6 plain/TLS, semantic macOS socket skip. Focused config 36/app 305/UI 224/
  CLI one/docs 15 and final Clippy passed. The lead inspected 88 styled
  synthetic buffers, including two reproduced/fixed protected-input regressions.
  Log: `/private/tmp/ignatius-verify-2026-10-25-density.log`; buffer provenance
  and scope are recorded in verification. Dragging and full US7 acceptance
  remain open. Density's source/Cargo ownership has been handed back.

W04 now shares scrollable content, wrapping and admission across copy,
generated UPDATE, production run, EXPLAIN ANALYZE and named parameters. Both
acceptance aliases stay blocked before the current final page or below usable
dimensions; inputs and complete command rails stay fixed. The lead reproduced
and repaired extraction regressions in redaction, late update-metadata modal
ownership and enlargement before repaint. Runtime supplies actual frame/backend
dimensions; the pure reducer owns the new `InputAtSize` admission policy.
The final focused repeat passed app 328/UI 241/runtime 27 (596 cases, zero
skips), Clippy and formatting. All source ownership is handed back to the lead.

The lead inspected representative first/end/middle styled frames from 152
actual synthetic Ratatui buffers across both densities, three truecolour themes
and ASCII/no-colour. Default 40x8 parameter and typed-PROD prompts retain input,
two body rows and command rails; the exact UPDATE tail is reachable. Evidence:
`/private/tmp/ignatius-w04-styled-reviewed-lay5bval/`. These are rendered-cell
checks, not native screenshots or proof of reading. Feature 018 T039/T040 are
checked after the combined locked full verifier passed 1,270 harness cases/996
library across 22 summaries, formatting, lints/API docs and PostgreSQL 18.6
plain/TLS. Its macOS socket remains a semantic skip. Log:
`/private/tmp/ignatius-verify-2026-10-25-review-and-panic.log`.

W07-062's isolated error/panic repair was reviewed and applied to root's two
terminal files. It retains actual acquired options atomically, restores them
before previous-hook output, and removes unsupported panic claims. The HOME-
free private clone passed 13 ordinary units, two PTY drivers and one inert
parent helper; the drivers exercised 16 actual owned macOS PTY children across
all mouse/paste/screen combinations, with canonical/echo/signal and raw-state
observations. It also passed Clippy/formatting. Patch SHA-256:
`cf3570a569025794995da01bffacfa9b1102036db75f14e5abf6350ad350b763`;
source/logs/manifest are under `/private/tmp/ignatius-w07-062-w2iPKH/`.
The combined full verifier passed and W07-062 is checked for that exact scope;
latest-source Linux/Windows, pinned/MSRV and native visuals remain separate.

W07-063 now observes uncaught unwinding outside libtest: all eight standalone
production-library guard/hook processes restored actual raw/canonical/echo/
signal state before previous/default panic output and exited 101. Immediate
Darwin PENDIN cleared after normal same-PTY line input, then full flags matched
exactly without reset. Evidence: `/private/tmp/ignatius-w07-063-u329k7er/`.
Only planning docs changed at the recorded `74eb155` build; application inputs
equal `d8a3ac3`. This is not a full injected application crash, abort, native
visual or Windows claim. Product source and the prior full-gate count unchanged.

W10-007's reviewed clean-`24db9c5` optimized-binary experiment completed 27
measured CLI children and 28 authenticated health/count checks without changing
the fixture. Three samples per case show pre-retention value allocation,
increasing notice retention and complete 8 MiB streaming values. Maximum
observed RSS was 42.67 MiB; this is not a process ceiling. Owned export payloads
were checked and removed. Source, helpers, manifest and results are retained
under `/private/tmp/ignatius-w10-007-AFKZrb/`; verification records exact scope.
W10-011's exact-clean-`d8a3ac3` real-writer experiment is complete and reviewed:
12 fresh exports plus 24 unchanged PostgreSQL 18.6/orders=3 checks, no stops,
retries or skips. Small/large paced medians were 8.031/8.109 s with
6.797/40.812 MiB peak RSS; all complete bytes/digests/four counters matched.
Only the 12 verified owned payloads were removed. Sources/report/raw evidence:
`/private/tmp/ignatius-w10-011-d8a3ac3-JVcSVr/`. This proves library-path
backpressure above BufWriter, not CLI cancellation, TLS or process ceilings.

W10-008's incoming-frame design remains unadopted. Root specified W10-013's
32-MiB logical retained-data allowance and typed-unavailability/output contract,
including execution-level disclosure when later nonvisible sets lose data;
its implementation was serialized after W10-012 and is now accepted above.
The earlier separate pure budget candidate passed 24 standalone arithmetic/admission
tests, a non-test warnings-denied build and formatting. The lead verified its
13 recorded artefacts. It is preparation only, with no Session/UI integration
or product memory-limit claim. The final macOS 64-bit ResultSet layout was
subsequently measured as 104 bytes; the accepted code uses each target's layout. Evidence: `/private/tmp/ignatius-w10-013-budget-OJB7A3/`.
Root adopted W10-012's complete notice policy under foundation REL-005, with fixed cumulative
allowances, precision-safe pending counts and explicit acknowledgement. Privacy
implemented in isolated exact `e5b8c72`; PostgreSQL peer reviews immutable core
snapshots. Admission/lifecycle reds and focused greens are retained. Independent
review found probe/describe phase mixing and a dropped pending-shortening edge;
contract `2918069` pins their repair plus nonmutating active-count snapshots at
actual source retirement/quit. Core03 passed its focused repeat and independent
peer re-review with no remaining core blocker; adapter/UI work now includes
explicit captured source retirement and bounded main-loop session installation.
The frozen adapter/UI/live handoff is now applied in the canonical working
tree. Root inspected 128 styled buffers, incorporated the bounded final
runtime/doctor review repair and live CI wiring, and passed the full 1,370-case
local verifier after its test-only transport correction. Root owns shared
records/policy; the notice implementation checkpoint is `d65024b`.
Representative hosted platform/major acceptance has also passed at `fda16f8`;
W10-012 is checked. W10-013 subsequently completed its isolated assignment and
is accepted at `54056c2` as recorded above. Native/release work stays open.

W10-009 is integrated after primary review: 87 private focused passes, followed
by root's 33 CLI units and all 14 new contracts on each plain/verified-TLS
PostgreSQL 18.6 route (61 integrated focused passes, zero skips). The canonical
three-file source/docs change passed the final combined full gate below and
W10-009 is checked. No persistent schema/data changed by its focused checks.

Completed worker lanes: privacy implemented W10-010 in an independent exact-`871db73`
clone/new SSD target: encoder/runtime progress must not count failed rows;
typed abandonment distinguishes confirmed flush from unknown file-row count.
Feature 021 FR-2112/T023-T025 pinned scope before code. PostgreSQL worker completed
frozen Linux arm64 pinned/MSRV/socket/PTY verification at clean `871db73`,
with only its new labelled resources and explicit root/COI preservation. That
frozen source excludes W10-009. Both workers leave canonical source/cache and
docs alone; root owns integration and the combined full gate.

W10-010's six-file patch is now primary-reviewed and applied. It preserves
BufWriter Drop salvage, counts only accepted complete rows and adds typed
flushed/unconfirmed reporting. Private proof: six behavioral reds/four controls,
73 focused passes including three read-only live export contracts, Clippy/fmt;
no native disk-full claim. Exact patch/evidence are retained in
`/private/tmp/ignatius-w10-010-evidence-20261025.txt`. A separate native peer
found no blocker and verified all 33 original moved tests. Feature 021
T023-T025 are checked after the final combined gate. The change is saved in
`918c0b1`.

Root also owns Feature015 T042's specified help follow-up. Four behavioral
regressions reproduced hidden typing/paste/Enter edits and the unreachable final
chord. One additional red proved the blank Space key label. A pure shared help
viewport, local navigation, matching overlay ownership and visible Space names
passed 20 selected cases after additional peer findings, including actual-cell
traversal with valid long/Unicode remaps. Native peer re-review found no remaining
blocker in those fixes. T042 is checked after representative inspection from
104 styled synthetic buffers and the final full gate. Both workers completed
their scoped reviews before the new resource assignments. Help is saved in `d8a3ac3`; root owns the next resource
contracts and coordinated measurement.

The final full verifier at modified `dd69f66`, including W10-009/010/help, passed
1,315 harness cases/1,027 library, formatting, lints/API docs and PostgreSQL 18.6
plain/TLS. The macOS socket remains a semantic skip. Log:
`/private/tmp/ignatius-verify-2026-10-25-help-and-export-final.log`.
The earlier 1,310-case run excludes five later peer regressions/repairs: actual
object Insert choices with/without an inspector, a chosen pane command and long
40x8 controls. All were reproduced, repaired and re-reviewed. The strengthened
actual-last-chord assertion also passed separately after the full run, without
production changes. Styled provenance: `/private/tmp/ignatius-help-styled-_hofm3y7/`.
These are local implementation/focused/full/live/rendered-cell results, not
current hosted/native-platform/hand-use or different-family acceptance.

Frozen `871db73` Linux acceptance/cleanup is complete: full library 996, socket
one, terminal six (1,003 outer harness cases, zero skips), actual pinned Rust
1.97.1 and Rust 1.90 compilation. Sixteen nested guard/hook PTY children are
separate observations, not additional outer passes. Exact scope, source/binary
identity, initdb-auth caveat and reviewed cleanup are in verification.

The lead alone owns CLI/runtime-sidecar writes, documentation, compatibility,
changelog and integration. No shared reducer/runtime writer is permitted.
Linux's clean `871db73` acceptance and task-only cleanup are complete and
exclude later CLI/export/help work. No shared/root fixture may be torn down by
a worker; only its explicitly assigned labelled resources may be cleaned.
Rendered-cell checks
do not establish native terminal appearance or hand-use acceptance.

No recursive agents or shared reducer/runtime writers. Root's PostgreSQL 18.6
fixture pair remains available; unrelated COI services and original branches
are preserved. The owner approved scoped OpenCode Go GLM-5.3 source review on
25 October, using included allowance only, then explicitly chose `Skip external
review` when the paid-fallback setting could not be verified. No code was sent.
This is the owner's exception to different-family review for today's work;
native independent review and local verification remain required.

Detailed sources, environments, exact logs and boundaries are in
[verification](operations/verification.md). Synthetic buffer images establish
rendered cells, not native terminal appearance. Native Terminal computer use
was blocked by tool policy. Scoped external source transmission now has owner
consent, then was cancelled by the owner's `Skip external review` instruction.
Different-family review was not performed. Hosted, Windows, participant,
full hand-use and release acceptance are separate open gates.

### Current security and governance evidence - 2026-10-25

- Fresh no-network/read-only Gitleaks 8.30.0 scans at clean `d8a3ac3`
  found no leaks: all 266 saved commits/11.11 MB and a verified immutable
  424-file tracked-source snapshot/5.14 MB scanned. Manifest tree digest:
  `284fb26412b54b2c568b1c01626a21d568fc6971fbe050fe088e29428062da4d`.
  Logs: `/private/tmp/ignatius-gitleaks-d8a3ac3-{history,source}-2026-10-25.log`.
  These include W10-009/010 and help; later changes need their own boundary.
- A no-network, read-only Gitleaks 8.30.0 history scan actually scanned 239
  commits/10.46 MB with no leaks. A separate 412-file modified-source snapshot
  (manifest tree digest `93b573dbfaffa6cf35d9b3f1346e362e4f03231fae37581a05942dd6ff6032f6`)
  scanned 4.77 MB with no leaks. These cover their recorded source snapshots,
  not future commits. Local logs are `/private/tmp/ignatius-gitleaks-history-2026-10-25.log`
  and `/private/tmp/ignatius-gitleaks-wave2-source-2026-10-25.log`.
- Fresh clean `21511f1` scans passed with no leaks: all 250 saved commits/
  10.77 MB and a verified immutable 417-file source snapshot/4.87 MB. Snapshot
  tree digest is `a1778b16636cb63b89614c11c1bd91b7057e9c037aca12f5883766a13af4ad4e`;
  its manifest is under `/private/tmp/ignatius-source-21511f1-q24p8etp/`.
  Logs use `/private/tmp/ignatius-gitleaks-21511f1-*-2026-10-25.log`. Later
  density changes are outside these frozen scans.
- Scheduled remote CI run `39226168252`, inspected read-only, failed actual
  rustls advisories and mutable PostgreSQL image drift on 19 October. Native
  OS jobs passed at remote `445ed82`; this is not today's local-candidate CI.
  Its drift loop stopped at 14, so that run proves nothing about 15-18 drift.
- Fresh maintainer/advisory checks led to precise patches: rustls 0.23.46,
  rustls-webpki 0.103.16, ctutils 0.4.4, Tokio 1.53.3 and webpki-root-certs
  1.0.11. All other lockfile versions and dependency edges were preserved.
  The all-workspace/all-features locked cargo-deny 0.20.2 audit passed with zero
  errors; six existing duplicate-version warnings remain. The same broader
  audit found missing xtask licence metadata, now the existing Apache-2.0
  licence. No audit exception or allowance was added. See
  [verification](operations/verification.md#local-security-maintenance---2026-10-25)
  for primary advisory sources and exact local scope.
- Live GitHub readback confirms public visibility; active main ruleset
  `22835887` requires PRs, resolved review threads and 13 CI contexts, with no
  bypass actors. Required approvals are zero, code-owner approval and strict
  up-to-date checks are off, and the three observed CodeQL contexts are absent.
  The `v*` tag ruleset `22835888` prevents updates/deletion. No setting changed.
- Private vulnerability reporting, secret scanning, push protection and
  Dependabot security updates are enabled. The private reporting route was not
  submitted to or tested for notification/response. Classic protection reads
  returned 403 through the integration and 404 through the owner CLI; neither
  negates the independently observed active rulesets. The release collection
  was empty. Naming/legal/domain and exact release actions remain owner gates.

Owner requested day-long autonomous development and a bounded team. Start:
`39d7923cf3b7d132c12a98bc081a454e45e1ec58`, clean branch
`w01/reconcile-1d841b4-onto-bd05b9d`, 16 commits ahead of the local tracked
`origin/main` before the read-only remote refresh described below. The prior local
commits and unrelated COI Docker containers are preserved. The active-feature
pointer was stale at 024 and now matches 025, whose US1-US4 are recorded in
the historical sections below; US5-US10 remain unchecked.

First-batch lanes (single writers, no recursive delegation) were W02 async-envelope
repair in the interactive runtime/reducer sidecar tests; W04 generated-UPDATE
privacy probes in a new integration-test file; lead-owned W10 saved-query and
atomic local-state recovery. Native workers inherit the lead's model settings.
The existing OpenCode Go connection and configured GLM-5.3 reviewer are
available for the required review on another model family; no overage or new
provider is authorised. The roadmap now reflects the existing 025 work rather
than describing 024 as the latest slice.

Automatic approval review rejected the attempted read-only OpenCode review
because transmitting unpublished repository changes to that external service
needs explicit owner consent. No review payload was sent then. The owner
subsequently approved scoped OpenCode Go GLM-5.3 review, limited to included
subscription allowance. Current vendor documentation says Extra Usage can
fall back to paid Console credit; the CLI does not expose that setting and
the browser Console requires sign-in. The owner answered the billing-fact
question with `Skip external review`. No inference or source transmission ran;
that instruction is the owner's exception to today's different-family gate.
Cross-lane native peer review found one W10 regression
(temporary basename too long); it was reproduced, repaired and re-reviewed.
Native independent review and local acceptance still apply; no different-family
review result is claimed.

Environment: macOS arm64, Homebrew Rust/Cargo 1.99.1 (the repository pins
1.97.1 for rustup, so this is explicitly a different local toolchain),
`DEVELOPER_DIR=/Library/Developer/CommandLineTools`, existing build cache on
the external SSD. Lead started only the repository's disposable PostgreSQL
18.4 plain/TLS fixtures. A bounded keep-awake process covers today's local run.
Phone pairing and mobile push delivery have not been verified; owner-only
decisions must remain actual chat/approval requests, never simulated input.

No new push, workflow dispatch, tag, signing, release, paid resource,
governance change or production operation is authorised by this progress
record. New local branch: `codex/autonomous-roadmap-2026-10-25`. The remote-main
query returned `445ed8228d344a160928456659c7ba932d4cbdef`. SSH fetch could not
use the existing signing agent; the authenticated GitHub connector confirmed
the repository is public, and a read-only HTTPS fetch succeeded. Its only new
changes since the shared baseline were lockfile dependency patches and CodeQL
action pins. Local merge `4cdf96e` preserves both histories and changed only
`Cargo.lock` and `.github/workflows/codeql.yml`. This did not merge anything on
GitHub or publish today's changes.

### First hardening batch - local verification

| Field | Record |
| --- | --- |
| Changes | W02 queues profile failures/catalogue reloads with connection generation and rechecks the reconnect-target slot under its lock. W04 omits parameter-derived server prose from parameterized errors and enables sticky value-free notices. W10 uses private exclusive atomic replacements and refuses linked/non-regular saved-query leaves. |
| Source | Starting commit `39d7923` plus the current explicitly modified/untracked files on the new local branch; no hosted or clean-candidate claim. |
| Environment | macOS 27.0.1 arm64, Homebrew Rust/Cargo 1.99.1, CommandLineTools developer directory, existing external-SSD build cache; disposable server reports PostgreSQL 18.4. |
| Focused evidence | W02 sender and target-lock regressions failed before fixes; interactive 19 and reducer 171 passed. W10 original temporary/link probes failed before fixes; configuration 13, history 14, query 10 and atomic helper 6 passed. W04 generated constraint failure leaked before the correction; 8 error units, 4 session units and 5 live plain PostgreSQL subprocess privacy contracts passed after it. |
| Full gate | First run failed a roadmap phrase-parity assertion after 898 library tests passed. Corrected the meaningful Feature 024 reference. The repeat `cargo --locked xtask verify` passed formatting, warnings-denied lints, API docs, the complete workspace and doc tests, including plain/TLS PostgreSQL. The harness reports 1,152 passing cases across 21 summaries; its socket case returns early and remains a semantic skip, not live evidence. |
| Verifier repair | Added workspace `--no-fail-fast` so later binaries run after failure. A failed workspace gate now labels configured fixtures as information rather than falsely reporting database/socket passes. |
| Review | Cross-lane native peer review found and re-checked the repaired W10 long-basename regression and found no remaining blocking W02/W04/W10 issue in scope. The owner subsequently chose `Skip external review`; different-family review was not performed, under that explicit exception. |
| Retention | Safe local verifier logs: `/private/tmp/ignatius-verify-2026-10-25-wave1.log` and `/private/tmp/ignatius-verify-2026-10-25-wave1-recheck.log`; regressions retained in sidecar/integration tests. |
| Open boundaries | Unix socket, native Windows/Linux, real terminal/screen-reader use, packaged-candidate privacy and release gates. External review was later skipped by explicit owner instruction. The separate verified-TLS repeat of all five privacy contracts passed with zero skips using the generated fixture CA and `sslmode=verify-full`. |

Local commits: `f8cbce8` W02 identity, `2017f03` W10 replacement boundaries,
`b845106` W04 privacy and its specified next W03 guard. The platform's existing
inline tests were also moved unchanged to a sidecar to follow the CodeQL test
path contract. The first full pass above used the pre-merge lockfile. The repeat
`cargo --locked xtask verify` against integrated `4cdf96e` plus the verifier
workflow/documentation edits also passed every enabled gate, with the same
1,152 harness cases and semantic socket skip. Its retained local log is
`/private/tmp/ignatius-verify-2026-10-25-wave1-upstream.log`. `actionlint` also
passed against the integrated workflow definitions. Hosted CI, cargo-deny,
gitleaks and CodeQL were not run in this batch.

Next independent work: the specified FR-2215 fresh string-semantics guard
(Feature 022 W03-034/035), W10 migration-backup exclusive reservation, and the
remaining Feature 025 stories. US5 preparation found contract details to pin
before coding: text-token contrast scope, exact theme-refusal rendering and
missing custom-definition wording, and late OSC 11 reply filtering. No theme
contract was silently changed to resolve those questions.

## W10 streaming export footprint 200k vs 2M rows - 2026-09-30

Measured the acceptance streaming-growth scenario on branch
`w01/reconcile-1d841b4-onto-bd05b9d` with the release binary against
disposable PostgreSQL 18.4 on localhost: `SELECT g, md5(g::text) FROM
generate_series(...)`, two fixed columns, CSV to a file, peak RSS from
`/usr/bin/time -l`. Machine: Mac Studio arm64, rustc 1.98.1, ignatius 0.1.0
release profile.

| Rows | Output bytes | Wall time | Peak RSS |
| --- | --- | --- | --- |
| 200,000 | 7,888,903 | 0.22 s | 2,933,216 |
| 2,000,000 | 80,888,904 | 1.77 s | 2,916,832 |

Ten times the rows adds sixteen kilobytes of peak memory: retained growth is
flat, not proportional. Time scales with bytes at roughly 45 MB/s on
localhost. Still open in W10: whole-process ceiling for one oversized value
or notice, p95 input/grid latency baselines, and the recovery matrix.

## W05 local server matrix 14-18 on the integration branch - 2026-09-30

Ran the full 53-test plain/TLS integration suite on branch
`w01/reconcile-1d841b4-onto-bd05b9d` against each supported major from the
reviewed digest map in `docker/postgres-images.env`, one disposable server at
a time on macOS arm64 with Docker Desktop. Every major passed 53/53:

| Major | Server version | Result |
| --- | --- | --- |
| 14 | 14.24 on aarch64-unknown-linux-musl (Alpine) | 53 passed |
| 15 | 15.19 on aarch64-unknown-linux-musl (Alpine) | 53 passed |
| 16 | 16.15 on aarch64-unknown-linux-musl (Alpine) | 53 passed |
| 17 | 17.11 on aarch64-unknown-linux-musl (Alpine) | 53 passed |
| 18 | 18.4 (existing `cargo xtask verify` gates) | pass |

One procedural note: the tests read the password from `IGNATIUS_TEST_PG_URI`
itself, so the URIs were exported with the synthetic fixture password via a
variable reference, never on the command line. The Unix-socket gate stays
skipped and the hosted matrix at candidate source stays open.

## W01/W02 integration branch: connection identity and bounds on the 025 base - 2026-09-30

Branch `w01/reconcile-1d841b4-onto-bd05b9d` (based on `origin/main` bd05b9d)
ports the local-only hardening onto the 025 base without dropping remote
behaviour: the reducer `ForConnection` envelope with generation increment on
profile switch, runtime generation checks plus envelope wrapping in connect,
execute, parameterized, explain, and cancel workers, provider `kill_on_drop`
with ms-aware timeout wording, 1 MiB retained-value refusal, 64 KiB notice
cap, and partial-acquisition terminal restore. The xtask second redactor was
deliberately not ported; the central redactor remains the single
implementation. Grid MIN/STEP stay at the remote 4/2. A direct merge into
local `main` 1d841b4 was attempted with `--allow-unrelated-histories` and
aborted: the histories share no merge base, every file conflicts, and an
automatic merge would risk dropping one side. Old `main` is retained
untouched; the forward line is this branch via pull request.

| Field | Record |
| --- | --- |
| Claim | W01 behaviour preservation plus W02 envelope/worker scoping and regression tests |
| Source | `w01/reconcile-1d841b4-onto-bd05b9d` e7b8059, pushed to origin; local `main` 1d841b4 retained |
| Environment | macOS arm64, Docker Desktop `desktop-linux`, disposable `postgres:18.4-alpine` plain/TLS fixtures |
| Method | `cargo xtask db up`; `cargo xtask verify`; `cargo xtask db down`; focused `app::update` envelope tests (2 new) |
| Result | Pass. Formatting, lints, API docs, workspace tests, doc tests, and database-backed plain/TLS gates all passed. Unix-socket slot skipped because `IGNATIUS_TEST_PG_SOCKET_URI` is not set. Pre-push hook passed with DB gates skipped (no development database in hook context) |
| Scope | Proves reducer envelope rejection and worker generation checks on the current branch. Does not prove hosted Linux matrix, socket job, Windows ConPTY, hand-terminal, provider-account, signing, provenance, or publication readiness |
| Retention | This section, the pushed branch, and PR https://github.com/tkomane/ignatius/pull/new/w01/reconcile-1d841b4-onto-bd05b9d |

## Feature 025 Phase 6: the first frame is useful (US4) - 2026-09-18

US4 is implemented on the `025-us4-first-frame` branch. The reducer and the
runtime gained the pinned connecting vocabulary (`resolving profile`,
`acquiring credential`, `TLS handshake`, `server handshake`, `loading
catalogue`): the runtime reports only the stage it can honestly observe
(plain or `sslmode=prefer` targets name the server handshake; a target that
requires encryption names the TLS handshake), the header shows the stage
with the target and the elapsed time in words at every tier, a failure keeps
the stage it failed in beside the unchanged diagnostic, and a real
connecting-to-connected transition focuses the editor and opens the tree's
first schema level once. An unconfigured first frame names one next action
instead of empty panes.

| Field | Record |
| --- | --- |
| Claim | T024-T027: FR-2510..FR-2512, SC-2505 - named connecting steps, a painted first frame, a productive first connected frame |
| Source | `025-us4-first-frame` branch, verified before the Phase 6 commit; based on `origin/main` c0045f6 |
| Environment | macOS 26.6.1 arm64, Homebrew Rust/Cargo 1.98.1, `DEVELOPER_DIR=/Library/Developer/CommandLineTools` because the Xcode licence is not accepted; disposable `postgres:18.4-alpine` plain/TLS fixtures |
| Method | `cargo fmt --all -- --check`; workspace clippy with warnings denied; focused sets (`ui::widgets::header` 9, `ui::widgets::objects` 7, `app::update` 169, `ui::widgets` 48, `--lib` 869); `cargo --locked xtask db up`; `cargo --locked xtask verify` (20 test binaries, 1,111 tests passed); `cargo xtask db down`; independent review of the whole slice |
| Result | Pass. All gates passed including the database-backed plain/TLS gates; the Unix-socket gate skipped because `IGNATIUS_TEST_PG_SOCKET_URI` is not set. Review found no blocking or substantive issues and nine minor ones; the two it recommended in-slice (a generation check before the step report, and a pure sslmode-to-stage test) plus six others were fixed, with the remaining honesty limit recorded below; re-review accepted |
| Scope | Proves reducer transitions, runtime step selection (by test of the pure mapping), and buffer-level rendering. Does not prove live terminal rendering, runtime timing under a real connect, Windows/Linux, or the catalogue-loading step as a visible transient: `loading catalogue` is the tree's own state, and the runtime's single opaque `session::connect` call cannot report a post-TLS failure separately from the TLS stage, so a `Require` target's authentication failure displays as `failed during TLS handshake` beside the unchanged diagnostic |
| Retention | This section, the `025-us4-first-frame` pull request, and the commit that carries it |

The task list names `src/connection/service.rs` as the step-reporting home,
but that file holds `pg_service.conf` parsing; the connect flow lives in the
runtime, so the vocabulary is in `src/app/model.rs` and the emissions are in
`src/cli/interactive.rs`. Nothing in FR-2510..FR-2512 requires a specific
file, and the task's focused `connection::service` command proves nothing
about this slice.

## Feature 025 Phase 5: a workable results grid (US3) - 2026-09-18

US3 is implemented on the `025-us3-grid` branch. The Results state line now
opens with the viewport range in the contract's shapes (`rows 120-160 of
1,248 retained`, the truncated and filtered forms, and no range rather than
`rows 0-0` in a pane with no room for a data row), beside the pinned
`sorted by {column} ascending|descending` wording and the existing server
order note. Column widths are the contract's minimum 4, maximum 80 and
2-cell keyboard step, and `Ctrl+K [` / `Ctrl+K ]` (configurable
`narrow-column` / `widen-column`) resize the selected column locally with no
execution effect and the selected record preserved. The grid contract's
NULL, empty and literal-`NULL` distinction is asserted on painted stripes at
all four colour depths; the keymap document carries both chord rows and both
bindable names, and the parity suite passes.

| Field | Record |
| --- | --- |
| Claim | T020-T023: FR-2507..FR-2509, SC-2507 - exact range wording, three-state sort wording, bounded resizing, keyboard reachability, zero executions |
| Source | `025-us3-grid` branch, verified before the Phase 5 commit; based on `origin/main` a165ebd |
| Environment | macOS 26.6.1 arm64, Homebrew Rust/Cargo 1.98.1, `DEVELOPER_DIR=/Library/Developer/CommandLineTools` because the Xcode licence is not accepted; disposable `postgres:18.4-alpine` plain/TLS fixtures for the verifier |
| Method | `cargo fmt --all -- --check`; workspace clippy with warnings denied; focused sets (`app::grid` 18, `ui::widgets` 32, `ui::keymap` 29, `app::discovery` 12, `app::update` 163); `--test documentation_matches_the_build` 15 and `--test keymap_contract` 2; `cargo --locked xtask db up`; `cargo --locked xtask verify` (20 test binaries, 1,090 tests passed); `cargo xtask db down` then `cargo xtask db status` reported `Not running.`; independent review |
| Result | Pass. All gates passed including the database-backed plain/TLS gates; the Unix-socket gate skipped because `IGNATIUS_TEST_PG_SOCKET_URI` is not set. Review found one substantive gap (no reducer-level test for the two new resize actions) and two minors (a degenerate-pane range overclaim and the footer hint cap hiding the new hints); the first two were fixed with tests watched failing first and re-review accepted, the third is recorded for the T046 documentation pass |
| Scope | Proves the pinned wording and bounds, the local-only resize and sort transitions, keymap reachability and the NULL distinction at buffer level. Does not prove live terminal rendering, mouse resizing (US6) or cross-platform behaviour |
| Retention | This section, the `025-us3-grid` pull request, and the commit that carries it |

## Feature 025 Phase 4: painted surfaces and colour depth (US2) - 2026-09-18

US2 is implemented on the `025-us2-surfaces` branch. The frame now owns its
background: at full-colour and 256-colour depth every cell is painted from
three elevation levels (`Surface`, `SurfacePane`, `SurfaceOverlay`), panes
and overlays carry their own surfaces with Clear-then-block overlays, and at
16 colours and below the same words render with no painted surface and the
existing modifier-only rules. A deterministic 6x6x6-plus-grey quantizer and
a fixed 16-colour family table sit behind one depth-aware conversion point
in `src/ui/theme.rs`. Detection follows the pinned precedence (forced-off,
then `--color-depth`, then `ui.color-depth`, then `COLORTERM`, then `TERM`,
then the 16-colour default) and is a pure function of captured
`TerminalFacts`. `doctor` reports the effective depth and its source label;
the `[ui]` template and the global `--color-depth` flag land with the
schema.

| Field | Record |
| --- | --- |
| Claim | T013-T019: FR-2503..FR-2506, SC-2502, SC-2503 - painted surfaces at truecolor/256, honest 16-colour and off, deterministic quantization, depth reporting |
| Source | `025-us2-surfaces` branch, verified before the Phase 4 commit; based on `origin/main` 889efa3 |
| Environment | macOS 26.6.1 arm64, Homebrew Rust/Cargo 1.98.1. The Xcode licence is still not accepted, so every cargo command used `DEVELOPER_DIR=/Library/Developer/CommandLineTools`; no system setting changed. Disposable `postgres:18.4-alpine` plain/TLS fixtures for the verifier |
| Method | `cargo fmt --all -- --check`; workspace clippy with warnings denied; the focused module filters (`ui::theme` 20, `ui::terminal` 10, `ui::widgets` 25, `ui::layout` 88, `config` 42, `diagnostics` 39, `cli` 97); `cargo --locked xtask db up`; `cargo --locked xtask verify` (20 test binaries, 1,075 tests passed); `cargo xtask db down`, then `cargo xtask db status` reported `Not running.`; independent review of the full slice |
| Result | Pass. Formatting, lints, API documentation, workspace tests, documentation tests and the database-backed plain/TLS gates all passed. The Unix-socket gate skipped because `IGNATIUS_TEST_PG_SOCKET_URI` is not set; that is a skip, not a pass. Every contract starting hex passed the extended contrast tests unchanged, so no adjustment was made. Review found no blocking or substantive issues and three minor ones (a wrong `no_color` doc comment, a full-frame test narrower than SC-2502's wording, and missing grey/cube-vs-grey quantizer tie assertions); all three were fixed and re-checked |
| Scope | Proves buffer-level rendering, quantization, detection, configuration refusal and doctor wording. Does not prove live terminal rendering at any depth, Windows or Linux behaviour, or the OSC 11 `auto` path (a later phase). The feature's own plan names Windows terminal evidence as an outstanding gap |
| Retention | This section, the `025-us2-surfaces` pull request, and the commit that carries it |

## Feature 025 Phase 3: pasted SQL arrives (US1) - 2026-09-18

US1 is implemented on the `025-us1-paste` branch. A delivered paste now
routes through the reducer to the surface that owns input, in the same peel
order a keystroke takes: the editor (at the caret, CRLF and CR normalised to
LF, one non-coalesced undo step, text over 1 MiB refused with the limit
named), masked password and parameter prompts, the name and update prompts,
the palette query, and the tree and result filters. A surface that owns
input but does not accept text sets `PasteNotice::Ignored`; no route emits
an effect, so a paste can never execute SQL. The editor route goes through
`edit_editor`, so a landed paste invalidates a stale server error marker and
the format notice exactly as typing does, and the footer rail shows the
newest paste or format notice.

| Field | Record |
| --- | --- |
| Claim | T010-T012: FR-2501 and FR-2502, no paste silently dropped, one undo step, bounded and normalised |
| Source | `025-us1-paste` branch, verified before the Phase 3 commit; based on `origin/main` 77c4124 |
| Environment | macOS 26.6.1 arm64, Homebrew Rust/Cargo 1.98.1. Mid-session the linker began refusing because the Xcode licence was not accepted; focused runs then used `DEVELOPER_DIR=/Library/Developer/CommandLineTools` per command. No system setting was changed; accepting the Xcode licence remains an owner action |
| Method | `cargo fmt --all -- --check`; workspace clippy with warnings denied; `cargo test --locked --lib app::editor` (27), `--lib app::update::tests::paste` (14), `--lib ui::widgets::footer` (6), `--lib` (799), `--test documentation_matches_the_build` (15), `--test release_notes_contract` (7) |
| Result | Focused and full-library sets pass, no failures and no skips. The reducer and editor tests were watched failing against the inert arm before the routing landed. Independent review found two substantive defects (a paste bypassed `edit_editor`, leaving a stale error marker and format notice; a refusal or ignored notice was invisible while a format notice was up) and three minor ones; all five were fixed with regression tests, and the review accepted the slice |
| Scope | Proves library-level paste routing, the editor edit semantics, the notice rail and the privacy boundary for masked prompts. Does not prove live terminal paste delivery in Warp or Windows Terminal, cross-platform line-ending delivery, or non-macOS builds |
| Retention | This section, the `025-us1-paste` pull request, and the commit that carries it |

The full `cargo --locked xtask verify` remains the Phase 12 gate (T050). A
live terminal paste check is a manual evidence gap.

## Feature 025 Phase 2 foundational extraction - 2026-09-18

Phase 2 (T002-T009) of `specs/025-gui-grade-experience/` is implemented on the
`025-gui-grade-experience` branch and merged as its own pull request before
any later phase starts. The 6,553-line `src/ui/layout.rs` became seven per-pane
widget modules under `src/ui/widgets/`; `layout.rs` keeps the orchestrator role
plus the paging and viewport helpers. A pure
`region_at(model, area, column, row)` returns `Region` values derived from the
same layout arithmetic the renderers use. `Presentation` is model state built
in `src/cli/interactive.rs` at startup, and `Message::Mouse` and
`Message::Pasted` are translated from terminal events into exhaustive inert
reducer arms. No rendered output changed.

| Field | Record |
| --- | --- |
| Claim | T002-T009 (structure only): the extraction is behaviour-preserving and the hit regions agree with what is drawn |
| Source | `025-gui-grade-experience` branch, verified before the Phase 2 commit; based on `origin/main` 66e28cd |
| Environment | macOS 26.6.1 arm64, Homebrew Rust/Cargo 1.98.1 |
| Method | `cargo fmt --all -- --check`; workspace clippy with warnings denied; `cargo test --locked --lib ui::layout`, `--lib app::update`, `--lib ui::widgets`, `--test documentation_matches_the_build`; the independent reviewer diffed every moved function against `git show 66e28cd:src/ui/layout.rs` and re-ran the focused sets |
| Result | Focused: 87 layout, 148 app::update, 15 widgets and 15 documentation-parity tests pass; clippy clean; every moved function byte-identical apart from visibility and path qualification. Review found one substantive hit-region defect (a filtered tree's rows were off by one in `src/ui/widgets/mod.rs`); it was fixed with the regression test watched failing first, and the review then accepted the extraction |
| Scope | Proves the extraction changed no rendered output in the render-to-string suites and that `region_at` matches the drawing arithmetic in both layout modes. Does not prove live terminal rendering, mouse behaviour (nothing consumes `region_at` until US6), or any later story |
| Retention | This section, the `025-gui-grade-experience` pull request, and the commit that carries it |

The full `cargo --locked xtask verify` was not run in this phase; the Phase 12
verifier run is the full-suite and live evidence gate. Unix-socket, Windows
input and live-terminal claims remain unverified.

## Feature 025 GUI-grade experience: specified; Phase 2 merged - 2026-09-17

The owner reported abandoning Ignatius for the VS Code Azure PostgreSQL
extension during real work against an Azure PostgreSQL database on
2026-09-17 because the extension was cleaner and simpler. That observation,
recorded honestly as sample size one, is the W09 observed-friction evidence
behind `specs/025-gui-grade-experience/`: a complete specification, plan,
research record, data model, four pinned-value contracts, quickstart and a
worker-decomposed task list, authored on the `025-gui-grade-experience`
branch. The feature covers painted surfaces with a three-level elevation
ladder and a colour-depth tier, user-owned and runtime-switchable themes
with a truthful OSC 11 `auto`, a workable results grid, named connecting
steps under a fully painted first frame, first-class mouse support with
full keyboard parity, movable and zoomable panes with a density setting,
quiet threshold-gated chrome, palette previews, and the paste fix. It links
to outcomes O2 and O3 and journeys J1, J2 and J3. `.specify/feature.json`
now names the 025 directory.

One defect was confirmed by code reading during specification: bracketed
paste is enabled (`src/ui/terminal.rs`) but no `Event::Paste` consumer
exists (`src/cli/interactive.rs` drops it), so pasting into the full-screen
client does nothing. Live terminal behaviour was not exercised; the finding
is from reading, and the fix is specified as User Story 1, not applied.

The task list is decomposed for the OpenCode multiagent setup in
`docs/operations/agent-orchestration.md`: a serialized foundational
extraction of `src/ui/layout.rs` into widget modules gates everything, the
five single-writer files route through one integrator lane, each slice
carries a pre-filled assignment block with owned paths, focused commands
and stopping conditions, and design-document amendments land with the
behaviour (keymap rows in the same change as their actions; narrative
documents in the Polish phase). Implementation started on 2026-09-18 with
the Phase 2 extraction recorded above.

The owner added a tenth user story on 2026-09-18, "The name materializes":
an original ASCII identity mark in the README and a bounded boot reveal in
the interactive client, riding the connecting wait. The specification, a
fifth pinned-value contract (`contracts/banner.md`: art, sweep, easing,
decode charsets, colour depth and README placement), the US10 tasks
T052-T054 and the T046 design-document amendments were added in the
specification change described here. Nothing in this amendment has been
implemented; the reveal's colour path depends on the US2 depth machinery
and its placement on the US4 connecting shell.

Design research was performed on 2026-09-17 by web reading, one pass per
source with citations and stated gaps, recorded in the feature's
`research.md`. Verification of this documentation-only change: the working
tree diff touches only the 025 specification directory,
`.specify/feature.json` and this file; the documentation-parity suite was
run against the unchanged design documents. The application test suite was
not rerun, no database fixture was started, and `cargo xtask verify` was
not run. The specification was committed on the `025-gui-grade-experience`
branch and submitted through the ordinary pull-request gate on 2026-09-17
at the owner's request; no tag, signing, release or publication was
performed.

## CodeQL test exclusion and advanced setup - 2026-09-11

CodeQL's default setup reported 32 high-severity `rust/cleartext-logging`
findings, all on test assertions that deliberately format password-like values
to prove they never reach output. Rust has no inline alert suppression yet
(github/codeql#21637), and default setup cannot be configured for a user-owned
repository, so the repository moved to advanced setup
(`.github/workflows/codeql.yml`) with a configuration file
(`.github/codeql/codeql-config.yml`) that ignores `tests/**` and `**/tests.rs`.

The unit test modules moved out of `src/app/update.rs` and
`src/connection/target.rs` into `tests.rs` files beside them so the exclusion
covers them; production sources keep the full default query set. The existing
32 findings are dismissed as test-only, and the first hosted run of the advanced
workflow on the pull request is the proof that the noise is gone.

## Public repository and guardrails - 2026-09-11

**Decision.** The owner made `tkomane/ignatius` public, for an operational
reason: every CI job was rejected before it started because the private Actions
quota was exhausted and the account's spending limit is zero. Public
standard-runner minutes are free, and the previously blocked runs executed
immediately after the change. `docs/operations/release.md` had deferred public
source until CI was green on all three platforms; that prerequisite was not met
at the time (the active W03 branch was red on Windows), so this is an owner
decision that overrides the deferred route, not completion of it.

**Pre-publication audit.** The full 97-commit history was scanned with the same
digest-pinned Gitleaks image CI uses: no leaks. No employer or client content,
private keys, credential files or internal endpoints were found, but the scan
missed one unexpanded internal acronym in three documents. It was generalised
across those documents on 2026-09-11 so the tree carries no client identifier.
The only credentials in the tree are the documented synthetic container
fixtures. Commit metadata includes the owner's public commit address.

**Enabled the same day.** Secret scanning and push protection, private
vulnerability reporting, CodeQL default setup (auto-detected rust, python and
actions; the setup API's explicit language list does not yet accept rust), an
Actions allowlist with SHA-pinning required, approval for all external fork
contributors, deletion of merged branches, a ruleset requiring a pull request
and all 13 CI checks on `main` with resolved review threads, and a ruleset
protecting `v*` tags from updates and deletion. The free plan does not include
non-provider secret patterns or validity checks; those remain disabled.

**Diagnosed and fixed: the Windows-only failure.** GitHub's Windows runner
image sets `PGPASSWORD` machine-wide for its preinstalled PostgreSQL.
`prepare_profile_target` read the process environment directly, so the picker
test's `target.password.is_none()` assertion failed on Windows for a reason that
had nothing to do with the profile under test. The picker body now takes an
`EnvSnapshot`: production still reads the real environment, and the test supplies
a fixed empty snapshot, matching the existing "resolution is a pure function"
rule in `src/connection/target.rs`. Focused evidence on 2026-09-11: `cargo fmt
--all --check`, workspace clippy with warnings denied, the three
`cli::interactive::tests::a_picker` tests, the 15 documentation-match contracts
and the 7 workflow contracts all pass locally. The first hosted Windows run for
the branched revision passed on 2026-09-11 in 2m40s, and the merge's
main-branch run passed as well; the check suite on pull request 4 is the
record. `Cargo.toml` named `github.com/tshiamo/ignatius` in its
`repository` field, which does not resolve to the public source; it now points
at `tkomane/ignatius`, and a later move of accounts can update the one field
again.

## W04 privacy probes and provider redaction fix - 2026-09-11

The W04 runtime-privacy probes found a real leak, and the fix ships with its
reproduction. A provider program that writes `Authorization: Bearer <token>` to
standard error produced a diagnostic in which the token survived, because the
single redaction implementation recognised URI userinfo and libpq keyword/value
secrets but not HTTP authorization headers. The redactor now covers inline
`Authorization` and `Proxy-Authorization` values (unquoted, quoted and
repr-style), keeps a known scheme visible, and removes bare bearer tokens.
Overlapping matches are merged, so a shorter match cannot leave a tail behind.
`docs/security/data-handling.md` gained the explicit redaction boundary, and
the threat-model row names the covered shapes and the residual folded or
unusual-shape limit.

Three probes accompany it: a live `IGNATIUS_LOG=debug` run with a named
parameter proves the expanded value reaches neither the log nor stderr; a
provider that never answers proves the timeout path yields a Connection
diagnostic; and the provider stderr regression test proves the redacted reason
survives rather than being dropped.

| Gate at the final source | Result |
| --- | --- |
| `cargo test --locked --lib diagnostics::redaction` | 15 passed |
| `cargo test --locked --lib connection::cloud` | 16 passed |
| `cargo test --locked --test cli_contract debug_logging_never_captures` | 2 passed, live against PostgreSQL 18.4 |
| `cargo --locked xtask verify` | Pass; full suite, plain and TLS database gates, one Unix-socket skip |

Not proven: the packaged-candidate repeat (W12), the panic path, the generated
update and refresh or clipboard log audits, and any non-macOS platform. No
product behaviour changed outside the redactor.

## W01 reconciliation and W03 reviewed-write evidence - 2026-09-10

**Baseline.** The working tree was clean at `247d1c7` and 21 commits behind
`origin/main`; a fast-forward to `6df522e` ("Record main integration state")
brought in the integrated chain for Features 012 through 024. Every task box in
`specs/012-schema-completion/tasks.md` through
`specs/024-retained-result-refresh/tasks.md` is checked, so the handoff that
named schema completion as the next priority predates the merge. The active
priorities are the delivery plan's W01 to W05 hardening packages, not a new
feature. W01 reconciliation is complete for the source tree: `HEAD` is
`6df522e`, the tree was clean before this session's changes, and the inherited
evidence remains valid only for the revisions it names.

**Fixed: `FROM ONLY` misresolved its relation.** `parse_relation` in
`src/query/update.rs` accepted the keyword `ONLY` as the relation name for
`SELECT ... FROM ONLY relation`, then took the real relation as its alias. With
a relation named `only` on the search path, a generated cell update could be
sent to that relation using row identity read from another table's result. The
source is now refused with a truthful reason; a quoted relation named `"only"`
still works. The new test was watched failing before the fix, and the
independent review confirmed no other accepted shape regressed. The
specification Edge Case, the compatibility wording, a checked T020 task and an
Unreleased CHANGELOG fix record the behaviour.

**W03 evidence: reviewed-write identity and truthfulness.** Four live tests
against disposable PostgreSQL 18.4 prove a composite quoted primary key (two
ordered predicates, exactly one intended row changed, neighbours untouched),
that review does not lock a row (a concurrent delete reports zero rows; a
concurrent non-key change is overwritten and reports one), and that
`restricted_reader` metadata is readable but not writable while the server
itself refuses the generated update with SQLSTATE 42501. A reducer assertion
proves the emitted parameterized effect binds to exactly the reviewed
`bound_sql`. The accepted concurrency semantics are documented in
`compatibility.md`: no lock, no conflict detection, no retry, no rollback.

| Gate at the final source | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked --lib query::update` | 10 passed |
| `cargo test --locked --lib app::update` | 148 passed |
| `cargo test --locked --test documentation_matches_the_build` | 15 passed |
| `cargo --locked xtask verify` | Pass; 995 workspace tests, 53 PostgreSQL integration tests live |
| Unix-socket integration | Skip; `IGNATIUS_TEST_PG_SOCKET_URI` is not set |

That verify run counted 995 workspace tests: 754 library, 3 archive helper, 51
CLI contract, 4 cloud identity, 15 documentation matches, 3 editor contract, 2
keymap contract, 1 native boundary, 3 password prompt, 53 PostgreSQL
integration, 1 Unix-socket harness returning early (the separate semantic skip
above), 80 release contract, 7 release notes, 2 release runtime, 1 release
schema, 3 terminal restoration, 7 workflow contract and 5 xtask tests, plus 0
documentation tests. No test failed.

Environment: macOS 26.6.1 on Apple silicon, rustc and cargo 1.98.1 (Homebrew),
image `postgres:18.4-alpine` digest
`sha256:9a8afca54e7861fd90fab5fdf4c42477a6b1cb7d293595148e674e0a3181de15`.
The container fixture ran on the deliberate CLI-only colima runtime; Docker
Desktop was uninstalled on 2026-09-10 and must not be reinstalled. A missing
`docker-credential-osxkeychain` made the standard compose pull fail until
`brew install docker-credential-helper` restored it. The standard path was then
re-validated with `cargo xtask db up` and the focused live test, and the
disposable services were removed with `cargo xtask db down`, after which
`cargo xtask db status` reported `Not running.` The runtime rules and the
colima lifecycle are recorded in `docs/operations/agent-orchestration.md`.

**Orchestration.** Project-local roles (explorer, implementer, reviewer),
routing, fallback and dated OpenCode Go offer observations are recorded in
`docs/operations/agent-orchestration.md`, with a schema-only `opencode.json`
and `.opencode/agent/` role files. Only OpenCode Go is authorised; no overage,
auto-reload or new provider was enabled. Independent review of both slices
found no blocking or substantive issues; minor observations are in the review
returns. This session ran its workers on the default `deepseek-v4.1-flash`
because agent-level model routing takes effect only after an opencode restart.

**Not proven.** Manual terminal use of the new refusal, Windows and Linux hand
checks, the Unix-socket route, PostgreSQL 14-17 for the new evidence (18.4
only), live cloud-provider authentication, and anything release-related. The
changes are committed on the `w03-reviewed-write-evidence` branch for
integration; no tag, signing, release or publication was performed.

**Integration state.** The repository became public on 2026-09-11 (owner
decision; see the section above) and hosted CI started executing. The Windows
job failed for an environment reason: the runner image sets `PGPASSWORD`
machine-wide and the picker test read the process environment. Pull request 5
isolated that test from ambient credentials, added the public repository
guardrails and merged as `ba284f9`; this branch is rebased on it. Hosted checks
for the rebased revision are recorded on pull request 4. The local
`cargo --locked xtask verify` result above, with the disposable database
running, remains the strongest local evidence.

## Agent planning handoff - 2026-09-04

The [roadmap](product/roadmap.md) now defines the path from the local feature
chain through integrated correctness, daily-use acceptance, verified release
and maintenance. Its [delivery plan](product/agent-delivery-plan.md) contains
16 bounded work packages with role ownership, dependencies, write boundaries
and exit evidence. Start with **W01 integration reconciliation**, retaining
Feature 024's completed local implementation and verification below.

Read the [dated baseline](product/planning-baseline.md) for all 26 feature
directories, [product acceptance](product/acceptance.md) for six outcomes and
eight reference journeys, and the [agent playbook](operations/agent-playbook.md)
for assignment and handoff. The architecture documents now include provider,
clipboard, persistence and session-identity boundaries. Rejected credential-
store/libpq work is not in the active backlog. No application behaviour or
feature checkbox was changed by this planning work.

GitHub readback on 2026-09-04 confirmed private `tkomane/ignatius`, remote main
`52872acd7c0e0e38c6b810723ccda5eee99a28bf` and unprotected main. Its
[CI run 33720098318](https://github.com/tkomane/ignatius/actions/runs/33720098318)
passed the executed OS, PostgreSQL 14-18 plain/TLS, PostgreSQL 18 socket,
MSRV, workflow, security and generated-output gates. The scheduled fixture-drift
job skipped. This source-bound hosted evidence does not cover local HEAD
`3168e7c` or later uncommitted features. Planning verification is separate from
the application runs below.
The private-vulnerability-reporting API returned HTTP 404, so that route's
availability or access remains unverified in W13; it is not labelled disabled.

**Planning verification:** all 15 existing
`cargo test --locked --test documentation_matches_the_build` contracts passed.
The roadmap's named Feature 024 entry was restored after that contract caught
its omission. A concurrent terminal-key documentation update was allowed to
settle and the final contract run passed against the updated files. Local link,
feature-inventory, package/outcome/journey coverage, prose and whitespace checks
passed across 25 documents and 87 local links. The 16-package dependency graph
is acyclic; all 26 feature directories, six outcomes and eight journeys are
covered. All five Mermaid blocks were reviewed as source; graphical rendering
was not performed. No fresh application full-suite, database, cloud-provider
or hand-terminal result is claimed by this documentation-only planning task.
The existing application results below retain their original scope.

| Planning deliverable | Verified repository evidence |
| --- | --- |
| Analyse product objectives and users | `product/planning-baseline.md` and six measurable outcomes in `product/acceptance.md`, grounded in the vision, personas and experience brief |
| Architect subsequent agent work | Updated context, component and runtime documents, with trust/data flows, identity contracts and extension rules |
| Build a thorough execution roadmap | Six milestones, all 26 feature directories, 16 scoped packages, dependencies, role ownership, risks, decisions, release and maintenance gates |
| Make agent assignments repeatable | `operations/agent-playbook.md`, synchronized AGENTS/CLAUDE entry points and an assignment/return template |
| Preserve evidence and work ownership | Existing feature implementation retained, current hosted baseline re-read, rejected work excluded, no feature checkbox or application source changed by the planning task |

The planning handoff is complete. Product implementation acceptance and release
readiness remain the work described in W01-W16. No commit, push, tag, signing,
release or publication operation was performed by this planning task.

## Where the work is

**Current continuation**: Feature 024 explicit retained-result refresh and the
first W02 identity-transition hardening slice are integrated into `main` at
merge commit `a8a2b19664699b46a2edc3fff9478eb38f60ae40`, pushed to
`origin/main` on 2026-09-04. The integrated source is now the resumption point;
the older local feature branch was deleted after the merge. With Results
focused, portable `F6`, the
command palette and the contextual footer request one deliberate refresh from
the retained source; terminals with enhanced modifier reporting also accept
`Ctrl+Shift+R`. Only one read-classified statement is eligible; the editor stays
unchanged, named parameters are prompted again, outcomes are visible, and
focus, filtering, sorting, reconnect or failure never replays the query.
Focused, live and locked-verifier evidence is recorded below; manual terminal
and screen-reader checks and the semantic Unix-socket gate remain separate
evidence boundaries. Feature 023 reviewable cell-to-UPDATE and Feature 022
prompted named parameters are integrated and have their evidence below.
Feature 020 connection picking and Feature 019 formatting are integrated as
well. Feature 012 schema-aware completion is in ancestor commit `3168e7c`;
Feature 017
connection trust remains implemented and was previously pushed to `main` as
`9f80bef3040ba80d017dae3d5d0ae120a4cfc264` on 2026-09-03. No tag, signing,
release or publication operation was performed for this integration. Feature 008 release evidence
remains the separate release-readiness boundary. Its documentation was first pushed at
`b1e032f0344b88c0002c8fb32c08be13d72d73d9`; the hosted candidate
evidence is bound to source revision
`259ac76de6477719b8a3515777f3623b24237dd6`. That revision hardens the hosted
workflow's deterministic archive builds (`/Brepro` for Windows) and corrects
the exact runtime bundle layout. The pre-push `cargo --locked xtask verify` gate
passed formatting, lints, 515 unit/layout tests, 39 CLI contract tests and 38
PostgreSQL integration tests against disposable PostgreSQL 18.4 services, with
no skips.

Owner-authorized non-publishing workflow run `33689674455` passed all target
archive, repeat-build comparison, runtime smoke and aggregate jobs. The
macOS, Windows and Linux repeat archives were byte-identical. Each runtime job
passed identity, diagnostics, configuration initialisation and validation,
non-interactive refusal, side-by-side candidate validation, controlled invalid
configuration exit 3 and known-good rollback validation. The retained
aggregate contains exactly nine ordinary files: three archives, one aggregate
record, one combined manifest, `SHA256SUMS` and three runtime sidecars. The
downloaded allowlist, record, combined manifest and archive checksums passed
independent local verification. Artifacts are retained through 2026-09-09.

The candidate is still correctly blocked. The readiness check names eight
issues: the canonical evidence path is not materialised, the source is detached
and untagged, the record is incomplete and non-publishable, and verified
signature and provenance evidence are absent. The runtime sidecars are
automated smoke evidence only and do not exercise a database query or the
direct `IGNATIUS_LOG=debug` privacy audit. The historical hosted candidate's
privacy failure and the local remediation remain documented in
`docs/operations/verification.md`.

T034 is complete. T033 remains open for Windows/Linux hand-terminal checks,
direct runtime privacy review of the corrected binaries, canonical evidence
materialisation and the remaining supply-chain evidence. T035 remains open
because the accepted release criteria are not all evidenced; the roadmap stays
in planning. No tag, signing, release or publication operation was performed.

The merged CI-hardening work preserves that hosted aggregate as historical
evidence while adding exhaustive local verification, Rust 1.90 and PostgreSQL
14-18 coverage, a real Linux Unix-socket job, immutable action and
workflow-security contracts, bounded jobs, semantic workflow linting, and
independent dependency and secret controls. Its release preflight freezes the
source and runs the same security and verifier gates before retaining target
evidence; the aggregate job rechecks transport, scope, target, product, source
and build identity before retaining its six-file package.

Those changes first passed locally in an isolated integration worktree, including
Actionlint and YAML parsing, 80 release contracts, 7 workflow contracts,
Cargo-deny 0.20.2, digest-pinned Gitleaks history scanning and Rust 1.90. The
full verifier passed PostgreSQL 18.4 plain and TLS; the Unix-socket check was
explicitly skipped because its URI was not configured. The later main CI
readback above now proves PostgreSQL 15/17, the socket job, Rust 1.90 and
workflow linting at that source. It does not prove the separate hardened
release preflight or a new release candidate's runtime evidence.
An explicit macOS Docker socket attempt is not counted as a pass: the bind
mount rejected PostgreSQL's socket-permission change before startup. The
socket job deliberately targets Ubuntu, where the runner filesystem supports
the required Unix-domain socket boundary.

**Earlier implemented product feature**: cloud identity authentication and its
read-only connection trust surface, implemented and pushed in
`9f80bef3040ba80d017dae3d5d0ae120a4cfc264`. The
owner asked for Entra ID first and for a first-class experience on other clouds,
and checking the other two turned that instruction from a generalisation into the
obvious shape: Azure, AWS and Google Cloud authenticate a PostgreSQL connection
identically. A command-line tool returns a short-lived bearer token, the token
is presented as the password, and the transport must be encrypted. Only the
command differs, so the command is data: three built-ins ship and
`[auth.providers]` defines a fourth without waiting for a release.

The interactive client now makes that route inspectable from the command
palette with `Connection and auth details`. The surface names the target,
environment, server posture, observed TLS state, provider command summary,
credential lifetime caveat, and provider remedy. It is display-only: opening it
does not execute a provider, refresh a token, or perform network I/O; arguments
and token values are never rendered. A password-authenticated session says that
no cloud token was requested instead of guessing which password route won.

Two refusals are the security of it. Nothing is fetched for a target whose
`sslmode` would permit an unencrypted connection - the check runs before the
program does, so the token was never asked for rather than asked for and
discarded. And nothing falls back to the password prompt: a token was accepted
or refused on its own terms, so asking a person would describe the wrong problem
and take a real password on the way. `postgres::connect` refuses outright if a
target names a provider and carries no credential, which turns a forgotten call
site into a loud defect rather than a quiet prompt.

Proven end to end against the TLS container with no cloud account: a provider
whose program prints the container's synthetic password, through the subprocess,
the extraction, the `SecretString` and a real authenticated session. What is
**not** proven is that `az`, `aws` and `gcloud` behave as documented - that needs
an account, and `docs/support/compatibility.md` carries a separate column per
provider rather than letting one word cover both.

Also: `query --format json` no longer writes `[]` for a run that failed, which
to a stdout-only reader was indistinguishable from a query that matched nothing.

**Feature 012 implementation**: the TUI and plain mode now consume one shared,
lexer-backed completion engine and one PostgreSQL catalogue snapshot with bounded
visible candidate lists.
The editor offers keywords, schema objects, relations, functions, columns,
aliases and CTEs at the cursor; acceptance quotes identifiers and is one undo
step, while dismissal leaves the buffer and cursor unchanged. Loading, stale,
unavailable, unreadable and bounded states are written in the UI. Explicit
completion remains available when automatic popups are disabled, and plain
mode uses `\complete` plus `\use` without executing a partial buffer. The focused
completion run, locked verifier, and live catalogue test pass against disposable
PostgreSQL 18.4. The Unix-socket gate is explicitly skipped because its URI is
not configured; cross-platform terminal evidence remains pending.

**Feature 013 implementation**: query failures now retain the server's
statement ordinal and structured schema, table, column, and constraint fields.
For a valid position in the unchanged buffer, the TUI moves the caret to the
server's answer, marks the line with `!`, emphasizes the smallest known token,
and keeps the error explanation visible. A changed buffer, missing position, or
unmappable position is labelled instead of guessed. Plain mode renders the same
statement, line, column, source excerpt, and caret without terminal control
sequences; failed JSON queries keep stdout empty and place the structured
diagnostic on stderr. The live PostgreSQL suite covers syntax, unique,
foreign-key, not-null, and check failures. Focused and full evidence is recorded
below; cross-platform terminal, screen-reader, and Unix-socket evidence remain
separate gaps.

**Feature 014 implementation**: the interactive grid is now a local, reversible
view over retained result rows. Sort cycles through ascending, descending, and
original server order without an execution effect and preserves the selected
source row. A searchable `Ctrl+K g` palette controls source-column visibility,
bounded widths, optional server type labels, and a frozen first visible column;
duplicate labels remain distinct by source position, the last visible column is
protected, and reset or a new execution clears result-specific shape. The
existing filter, inspector, expanded row, editor, history, plain, JSON, and
streaming-export contracts remain separate.

**Feature 015 implementation**: guided discovery is now derived from the current
model and the active configured keymap. The first frame names the connection
state and a valid next action; empty and blocked editor, result and object states
explain their boundary; and the footer presents no more than five contextual
action/key pairs. The general command palette identifies itself, searches by
intent, groups useful actions, and keeps prerequisites beside unavailable chord
entries. Opening, searching, rendering and dismissing these surfaces are
presentation-only and do not execute SQL, reload metadata, write files, record
history, transfer clipboard data, or persist onboarding state.

**Feature 018 implementation**: copying a retained text cell is now an explicit,
opt-in terminal action. `Ctrl+K c`, the inspector and the command palette stage
only the result job, source row, source column and UTF-8 counts; confirmation
revalidates that identity before creating the redacted payload. The interactive
runtime writes one base64-framed OSC 52 sequence and flushes it. Disabled,
NULL, empty, oversized, stale, unsupported and failed paths remain value-free,
and success reports bytes and characters while leaving terminal acceptance
unconfirmed. The terminal, SSH path, or multiplexer may observe or retain the
value; the client never reads or clears the destination. Plain, JSON, NDJSON,
history, export and SQL editing remain outside the transport boundary.

**Feature 019 implementation**: the editor and plain mode now share one bounded,
deterministic SQL formatter. `Ctrl+Shift+F`, `Ctrl+K q`, the command palette,
and plain `\format` format the complete local buffer without contacting
PostgreSQL or creating any effect. Major clauses, boolean predicates and
eligible lists receive readable layout; strings, quoted identifiers,
dollar-quoted bodies and comments remain byte-for-byte exact. A changed buffer
is one undoable edit with logical cursor recovery, while empty, comment-only,
malformed and over-limit input remains untouched with value-free next-action
wording. Plain mode keeps the formatted statement pending, writes its sanitized
preview to stderr, and leaves result stdout unchanged.

**Previous**: the four open decisions are closed, and the product has a
direction rather than a finished roadmap. The owner named the real requirement
on 2026-08-16 - Microsoft Entra ID against Azure Database for PostgreSQL, for a
production application - and it turns out not to need libpq at all: Entra
authenticates with a token presented as the password over TLS, which this
adapter already does. ADR-0012 records that and supersedes ADR-0009. The
credential store is rejected (ADR-0011), copy goes through OSC 52 opt-in
(ADR-0013), and `docs/product/experience-roadmap.md` sets out what "the best
experience anyone has used" means in concrete features, first of which is
completion that knows the schema. Specifications were written for cloud identity
(since renamed to `specs/011-cloud-identity/`) and completion
(`specs/012-schema-completion/`); neither was implemented at that point.

Also fixed: the two Feature 005 editor defects the audit of `555203f` found.
Enter now reaches `Editor::insert_newline()` so indentation survives a line
break through the real key path, and every cursor movement ends the undo
coalescing run so typing either side of a move is two undo steps. Both are
proven by tests that were watched failing with the fix removed - and the first
version of the movement test passed without the fix, so it was rewritten until
it could fail.

That handoff also unblocked `tests/editor_contract.rs`, the acceptance contract
for the same feature, which had been held behind `#[ignore]` waiting
for it. Two steps in it needed correcting and both are the same mistake in
different clothes: it removed inherited indentation with forward-delete, which
was a no-op that happened to leave the right text behind while Enter still
inserted a bare newline. Backspace is what a person would press and what the
implemented behaviour requires. The pty half also asserted only that
`FROM orders AS o` appeared somewhere, which a line still carrying four
inherited spaces satisfies; it now says the clause is top level. The three
contracts are active and pass in the normal focused test run.

**Previous**: consolidation, and the bug it found. Five chords - the
definition panel, dependencies, save, open and write - were documented, palette-
listed and bound to nothing: the features worked and no key reached them. A new
suite compares the keymap document, the bindable action names, the profile
fields and the exit codes against the build in both directions, and it fails when
either side drifts. That is checked by making each side drift on purpose.

**Previous**: consolidation. The password prompt's happy path is now
proven under a real pseudo-terminal against the container - typed, connected,
and the password absent from the transcript afterwards - which was the largest
gap in recent work. Four features had been built without specifications, against
the constitution's own rule; `specs/010-asking-and-keeping/spec.md` records them
and says plainly that it was written after the fact.

**Previous**: writing the rows on screen to a file, and saved queries.
The export from the client says how many rows it will write and what it will not
contain before it writes anything, because what is on screen is not what the
query returned whenever the result was truncated.

**Previous**: saved queries. `Ctrl+K w` and `Ctrl+K o` write and open
ordinary `.sql` files in the directory `config paths` has advertised since the
first release and nothing had ever used. A name is checked before it reaches the
filesystem, and that check is tested as the security boundary it is.

**Previous**: `config init`, a password prompt in plain mode, and named
connections. ADR-0011 proposes where a stored credential would live and is
waiting on the owner: `.pgpass` already exists and is shared with `psql`, so
whether to carry a keyring dependency at all is a decision, not a default.
Plain mode now asks without echoing when the server demands a password, on the
same rule the client follows: a terminal at both ends or no question at all.

**Previous**: named connections. A `[profiles]` table says where a
database is and how it is classified, reached as `@name` or `--profile name`. The
classification is the reason it exists: written down once, the production write
guard applies every time. A profile that tries to hold a password is refused by
name. Specified in `specs/009-connection-profiles/spec.md`.

**Previous**: a password prompt. When the server refuses for want of a
password, the client asks for one and retries; the characters are masked, held
only until the attempt is made, and printed by nothing. That closes half of the
"no password prompting" gap - the full-screen client. Plain mode still relies on
the other password routes.

**Previous**: configurable key bindings. A `[keys]` table in
`config.toml` replaces the built-in binding for an action; an unknown action
name, an unreadable key and two actions on one key are all errors reported before
the terminal is taken. That completes roadmap Feature 007 apart from
hand-verification, which is evidence rather than code.

**Previous**: dependency navigation. `Ctrl+K y` lists what an object is
used by and what it depends on, with the reason for each edge, following the two
edges PostgreSQL records - view rewrite rules and foreign keys - and saying that
a function body's reads are not among them. That completes roadmap Feature 005.

**Previous**: the object tree has a connection of its own, so a long
query cannot delay it. Same resolved target, moved rather than re-derived, with
two deliberate differences the server can see: an `application_name` saying it is
the tree, and a read-only session. If it cannot be opened the tree shares the
session's connection and the header says so.

**Previous**: indexes and extensions in the object tree, and object
definitions. `Ctrl+K d` on an object in the tree
shows what it is, coloured by the same lexer that colours the editor. Views,
indexes and functions come from PostgreSQL's own renderers; a table is assembled
from its columns, constraints and indexes and is labelled as a description rather
than a script. Specified in `specs/007-object-definitions/spec.md`.

**Previous**: a filter over the result rows, on the same key that filters
the object tree. It searches retained rows, which is all there is to search, and
the count line says so: `matching 3 of 10000 retained rows, of 200000 returned`.
Row numbers stay the rows' own, and the inspector and expanded view follow the
selection to the real row. That leaves copying a value out as the only unbuilt
part of Feature 004, and it is waiting on the clipboard decision.

**Previous**: the statement history. Interactive sessions record what ran,
`Ctrl+K s` searches it and puts a statement back in the editor, and every control
over it is explicit: a credential-bearing statement is never written, recording
pauses for a run (`--no-history`) or a session (`Ctrl+K v`), configuration can
switch it off entirely, and `ignatius history list` and `clear` show and remove
what is kept. Scripted `query` runs are not recorded. Specified in
`specs/006-statement-history/spec.md`.

**Previous**: syntax colouring, and a real editor for the SQL buffer.
Keywords, literals, numbers, comments, quoted identifiers and placeholders are
coloured from the statement lexer's own rules rather than a second set, and a bar
in the gutter marks the statement `Ctrl+T` would run. Vertical movement with a
remembered column, line and buffer ends, word movement and deletion, movement by
a screenful, and undo and redo a word at a time including over loaded text. The
window follows the cursor rather than being stored, so there is one source of
truth for where the cursor is. Specified in `specs/005-sql-editing/spec.md`.
Syntax highlighting and query history are the rest of roadmap Feature 003.

**Previous**: reading a result. `Ctrl+K x` lays one row down the screen,
one column per line; Enter on a cell opens it in full, wrapped, scrollable, with
what the value is stated in words. Specified in
`specs/004-result-inspection/spec.md`. That is two of the four items Feature 004
had left. Result filtering and copying a value out remain; copying waits on a
decision about the clipboard route, not on time, because it moves data out of
this process.

**Previous**: a plain, line-oriented client behind `--plain`. No
alternate screen, no raw mode, no cursor addressing: it works in `TERM=dumb`,
stays in the scrollback, and can be driven by a pipe. It is the accessibility
item that had been unchecked in the Feature 001 quality checklist since it was
written.

**Previous**: transaction state, read from the server rather than inferred.

**Previous**: 006, production-aware safety. A production-classified
connection holds back writes until they are confirmed, and `--read-only` asks
the server to enforce it.

**Previous**: transport hardening. `verify-ca` and client certificates
are implemented natively and tested against a TLS server, which closes the
largest honesty gap the project had: the headline differentiator had never been
exercised against a server that speaks TLS.

**Previous**: 004, result export. Streaming export is implemented and
verified with a 200,000-row result in 13 MB of resident memory.

**Previous**: 003, credential routes. Password files and service files
are implemented and verified against a real server.

**Previous**: 002, object navigation. Implemented and verified on macOS
and in CI. Feature 001 is complete apart from the hand-verification gaps below.

The owner asked for navigation ahead of the libpq migration in ADR-0009. The
reorder is safe because this feature touches no credential route: it reads the
catalogue over an existing session.

**Product name**: Ignatius, confirmed by the owner on 2026-08-15. The
availability check is recorded in `docs/product/landscape.md`. A trademark search
and a domain remain outstanding before publishing; neither blocks development.

## Feature 024 verification - 2026-09-04

Feature 024 is integrated into `main` and remains separate from release
readiness. The interactive client exposes an explicit
portable `F6` action, an enhanced-terminal `Ctrl+Shift+R` alias, a command-
palette entry and a contextual Results hint. Refresh reads only the retained
`last_sql` source, requires exactly one
read-classified statement and a usable non-failed session, leaves the editor
unchanged, and refuses multi-statement, write, plan, missing-result and
unavailable states without an execution effect. Named parameters are prompted
again without retaining entered values. The old snapshot stays visible while
the refresh runs, and success, cancellation, failure and unknown connection
outcomes are distinct. Passive result actions never trigger a refresh.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked --lib refresh` | 14 passed |
| `cargo test --locked --lib app::discovery::tests::retained_result_refresh` | 1 passed |
| `cargo test --locked --lib a_retained_result_refresh` | 1 passed |
| `cargo test --locked --lib a_refused_retained_result_refresh` | 1 passed |
| focused keymap reachability, configured-key and printable-input tests | 3 passed |
| `cargo test --locked --test cli_contract retained_result_refresh_stays_out_of_noninteractive_machine_output` | 1 passed |
| `cargo test --locked --test documentation_matches_the_build` | 15 passed |
| `git diff --check` | Pass |

The focused evidence proves retained-source execution rather than editor-buffer
execution, editor text and revision preservation, named-parameter re-prompting
including empty input, source classification and multi-statement refusal,
zero-row eligibility, failed-transaction and connection refusal, visible
in-flight and outcome wording, cancellation without retry, connection loss with
the old snapshot preserved, ordinary history behaviour, no passive replay,
configured-key discoverability, printable `r` preservation, ASCII output and a
narrow refusal layout. The non-interactive contract confirms that refresh state
and a synthetic parameter value remain outside machine output.

The final authoritative `cargo --locked xtask verify` exited successfully in a
host context that could inspect the disposable services. Formatting, lints, API
documentation, workspace tests and documentation tests all passed. The
workspace test gate ran 990 cases: 753 library tests, 3 archive-helper tests,
51 CLI-contract tests, 4 cloud-identity tests, 15 documentation matches, 3
editor-contract tests, 2 keymap-contract tests, 1 native-boundary test, 3
password-prompt tests, 49 PostgreSQL integration tests, 1 Unix-socket harness
test, 80 release-contract tests, 7 release-note tests, 2 release-runtime tests,
1 release-schema test, 3 terminal-restoration tests, 7 workflow-contract tests
and 5 xtask tests. Documentation tests ran 0 tests and passed. Plain and TLS
database-backed gates passed against disposable PostgreSQL 18.4 using
synthetic credentials from `docker/dev.env`.

The semantic Unix-socket integration gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` was not set; the harness returning without that
URI is not live socket evidence. Manual confirmation in Warp, Windows Terminal,
Linux terminals, SSH and multiplexers, screen-reader use, reduced-motion and
live-resize checks remain unverified. The run used Homebrew Rust/Cargo 1.98.0
and PostgreSQL 18.4; broader PostgreSQL matrix, hosted toolchain and
cross-platform evidence remain separate. Release readiness, signing,
provenance, publication and owner authorization remain separate and are not
implied by this green local verifier. The disposable services were torn down
with `cargo xtask db down`, and `cargo xtask db status` reported `Not running.`
No tag, signing, release, push or publication operation was performed.

## W02 identity-transition hardening slice - 2026-09-04

The reducer now treats a connection-loss message as the boundary for every
server-bound prompt and running identity. It discards production confirmations,
analyzed-plan confirmations, named-parameter prompts, update metadata/value/review
state and late execution markers before the runtime's stale completion arrives.
It sets transaction state to `Unknown`, preserves the prior retained result, and
keeps a pending copy available because copying that already-retained snapshot is
local and does not contact the server. Refresh remains bound to its retained
source when the editor changes during the request.

The focused W02 checks passed: refresh-source/editor interleaving, connection
loss across parameter, refresh-parameter, production, plan and cell-update
prompts, local copy after connection loss, and late execution identity cleanup.
The refreshed `cargo --locked xtask verify` exited successfully after this
reducer change: 753 library tests and 990 workspace tests passed, along with
formatting, lints, API documentation, documentation tests and the plain/TLS
PostgreSQL gates. The Unix-socket semantic gate remained skipped because
`IGNATIUS_TEST_PG_SOCKET_URI` was not set. Runtime connection-generation
interleavings beyond this reducer slice, the broader PostgreSQL matrix, native
terminal evidence and hand acceptance remain open under W02 and later
packages.

## Feature 023 verification - 2026-09-04

Feature 023 is integrated into `main` and remains separate from release
readiness. The interactive client now turns one selected
cell from a retained direct single-table `SELECT` into a conservative,
reviewable `UPDATE`. It resolves bare relations through the active session
search path, reads live relation kind, read and update privileges and ordered
primary-key metadata, then keeps the replacement and key values in secret
parameter bindings. Production and server read-only sessions refuse before
replacement input. The exact bound statement is shown in a separate review;
only its Enter emits one parameterized execution, and the prior result remains
a snapshot rather than being rerun.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo test --locked --lib query::update` | 9 passed |
| `cargo test --locked --lib app::update::tests::cell_update` | 3 passed |
| stale metadata identity reducer test | 1 passed |
| generated-update snapshot and no-rerun reducer test | 1 passed |
| `cargo test --locked --lib app::discovery::tests::cell_update_is_discoverable_only_for_a_retained_read_write_result_source` | 1 passed |
| `cargo test --locked --lib ui::layout::tests::cell_update` | 2 passed |
| `cargo test --locked --test documentation_matches_the_build` | 14 passed |
| focused live table-update PostgreSQL check | 1 passed against disposable PostgreSQL 18.4 |
| focused live view-kind refusal PostgreSQL check | 1 passed against disposable PostgreSQL 18.4 |
| `git diff --check` | Pass |

The focused evidence proves direct projection and alias mapping, trailing
multiple-statement refusal, joins, expressions, CTEs, set operations,
duplicate output, missing and NULL keys, primary-key target refusal, quoted
identifiers, literal escaping, empty text, NUL and 16 KiB bounds, redacted
debug state, stale result identity, production and read-only refusal, live
search-path resolution, primary-key discovery, update privilege and view-kind
metadata. The renderer checks the value prompt, literal semantics, exact bound
review statement, no-send boundary, narrow output and ASCII output. The live
table check proves no row changes before the execution effect, one intended row
changes after confirmation, and a deliberate read sees the replacement. The
live view check proves that a non-table relation is reported before the
interactive refusal.

The authoritative `cargo --locked xtask verify` exited successfully with the
disposable `postgres:18.4-alpine` plain and TLS fixtures running and synthetic
credentials from `docker/dev.env`. It passed formatting, lints, API
documentation, 737 unit and layout tests, 50 CLI-contract tests, 3
archive-helper tests, 4 cloud-identity tests, 14 documentation matches, 3
editor-contract tests, 2 keymap-contract tests, 1 native-boundary test, 3
password-prompt tests, 49 PostgreSQL integration tests, 80 release-contract
tests, 7 release-note tests, 2 release-runtime tests, 1 release-schema test, 3
terminal-restoration tests, 7 workflow-contract tests, 5 xtask tests, and the
documentation tests. Plain and TLS PostgreSQL database gates passed.

The semantic Unix-socket integration gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. The socket harness returned without a
configured URI; that is not live socket evidence. Manual confirmation in Warp,
Windows Terminal, Linux terminals, SSH and multiplexers, screen-reader use,
reduced-motion and live-resize checks remain unverified. The available local run
used Homebrew Rust/Cargo 1.98.0 and PostgreSQL 18.4; broader PostgreSQL matrix,
hosted toolchain and cross-platform evidence remain separate. Release
readiness, signing, provenance, publication and owner authorization remain
separate and are not implied by this green local verifier. The disposable
services were explicitly torn down with `cargo xtask db down`, and `cargo xtask
db status` reported `Not running.` No tag, signing, release, push or publication
operation was performed.

## Feature 022 verification - 2026-09-04

Feature 022 is integrated into `main` and remains separate from release
readiness. The full-screen and plain interactive clients
recognize bounded `:name` placeholders only in executable SQL, prompt once per
distinct name in first-use order, accept empty text, and keep the original
template in the editor and history. Values are held in `SecretString`, shown
only as a mask, and bound as escaped PostgreSQL text literals at the existing
simple-query boundary. Non-interactive `query` accepts only complete
`--param-env NAME=VARIABLE` mappings and validates them before target work.
NUL is refused, and server positions after expansion are reported without a
guessed template caret.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo test --locked --lib parameter` | 25 passed |
| `cargo test --locked --test cli_contract named_parameter` | 1 passed |
| `cargo test --locked --test documentation_matches_the_build prompted_parameters` | 1 passed |
| `cargo test --locked --test postgres_integration parameterized` | 3 passed against disposable PostgreSQL 18.4 |
| `cargo test --locked --test password_prompt plain_parameter` | 1 passed through a real macOS pseudo-terminal against disposable PostgreSQL 18.4 |
| CLI `--param-env` probe | Pass; stdout contained only the requested CSV data |
| Missing mapping against an unreachable target | Pass; usage error returned before connection work |
| `git diff --check` | Pass |

The focused evidence proves protected-region scanning, cast exclusion, first-use
ordering, repeated-name reuse, adversarial literal escaping, empty values, NUL
refusal, the 64-name limit, masked prompt rendering, cancellation without an
effect, template-preserving history and diagnostics, redacted effect and log
descriptors, exact environment mapping validation, data-only stdout, and honest
post-expansion error locations. The live PostgreSQL checks also prove execute,
stream, escaped and repeated values, empty text, NUL refusal before send, and
server-confirmed cancellation. The pseudo-terminal check proves that plain
mode accepts a hidden answer and that the returned value appears once as data,
not as prompt echo.

The final authoritative `cargo --locked xtask verify` exited successfully with
the disposable `postgres:18.4-alpine` plain and TLS fixtures running and
synthetic credentials from `docker/dev.env`. It passed formatting, lints, API
documentation, the complete 720-test library suite, 50 CLI-contract tests, 3
archive-helper tests, 4 cloud-identity tests, 13 documentation matches, 3
editor-contract tests, 2 keymap-contract tests, 1 native-boundary test, 3
password-prompt tests, 47 PostgreSQL integration tests, 80 release-contract
tests, 7 release-note tests, 2 release-runtime tests, 1 release-schema test, 3
terminal-restoration tests, 7 workflow-contract tests, 5 xtask tests, and the
documentation tests. Plain and TLS PostgreSQL database gates passed.

The semantic Unix-socket integration gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. The socket harness returned without a
configured URI; that is not live socket evidence. Manual confirmation in Warp,
Windows Terminal, Linux terminals, SSH and multiplexers, screen-reader use,
reduced-motion and live-resize checks, and live cloud-provider account routes
remain unverified. The available local run used Homebrew Rust/Cargo 1.98.0 and
PostgreSQL 18.4; the broader PostgreSQL 14-18 matrix and hosted toolchain
evidence remain separate. Release readiness, signing, provenance, publication,
and owner authorization remain separate and are not implied by this green local
verifier. The disposable services were explicitly torn down with `cargo xtask
db down`, and `cargo xtask db status` reported `Not running.` No tag, signing,
release, push, or publication operation was performed.

## Feature 021 verification - 2026-09-04

Feature 021 is integrated into `main` and remains separate from release
readiness. Interactive export now chooses CSV, TSV, JSON,
NDJSON or Markdown in a searchable palette before the destination path. The
choice is carried through the existing retained-row, filter, no-overwrite and
atomic export boundary; the filename extension is never consulted. CLI INSERT
output requires an explicit destination table, quotes table and column
identifiers, preserves NULL, emits escaped PostgreSQL text literals without type
inference, and refuses duplicate labels, NUL text and header suppression.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo test --locked cli::output --lib` | 25 passed |
| `cargo test --locked app::update --lib` | 126 passed |
| `cargo test --locked ui::layout --lib` | 82 passed |
| `cargo test --locked cli::interactive --lib` | 14 passed |
| `cargo test --locked --test documentation_matches_the_build` | 12 passed |
| `cargo test --locked --test cli_contract` without database environment | 48 passed; database cases skipped |
| `git diff --check` | Pass |

The focused evidence proves deterministic format ordering, searchable choice,
no effect before path acceptance, retained and filtered row scope, compact and
ASCII wording, output safety for hostile identifiers and literals, NULL and
empty-text distinction, NUL and duplicate-label refusal, header validation,
buffered/streamed byte equivalence, existing-format stability, and no
decoration on machine output. The interactive JSON route also preserves the
server's original row count and truncation fact while writing only retained
filtered rows. The CLI contract covers validation before connection work,
streamed file output, and the explicit application of generated INSERT data to
a disposable probe table.

The authoritative `cargo --locked xtask verify` exited successfully with the
following environment: `rustc 1.98.0` and `cargo 1.98.0` from Homebrew, against
the local `postgres:18.4-alpine` image
`sha256:db676a0ed906c00f55020fb8999e4fb30c598bf5c3b5c188630aef2812d3f11d`.
It passed formatting, lints, API documentation, the complete 703-test library
suite, 49 CLI-contract tests, 3 archive-helper tests, 4 cloud-identity tests,
12 documentation matches, 3 editor-contract tests, 2 keymap-contract tests, 1
native-boundary test, 2 password-prompt tests, 44 PostgreSQL integration tests,
80 release-contract tests, 7 release-note tests, 2 release-runtime tests, 1
release-schema test, 3 terminal-restoration tests, 7 workflow-contract tests,
5 xtask tests, and the documentation tests. Plain and TLS PostgreSQL database
gates passed. The live INSERT contract generated, streamed, and explicitly
applied the statements to the disposable probe table, confirming three rows.

The semantic Unix-socket integration gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. The workspace socket harness safely
returned without a configured URI; that is not live socket evidence. Manual
confirmation in Warp, Windows Terminal, Linux terminals, SSH and multiplexers,
screen-reader use, reduced-motion and live-resize checks, and live
cloud-provider account routes remain unverified. The pinned rustup 1.97.1
toolchain and the broader PostgreSQL 14-18 matrix remain separate hosted or
environment evidence gates; this run used the available Homebrew 1.98.0 and
PostgreSQL 18.4 fixtures. Release readiness, signing, provenance, publication,
and owner authorization remain separate and are not implied by this green local
verifier. The disposable services were explicitly torn down with
`cargo xtask db down`, and `cargo xtask db status` reported `Not running.` No
tag, signing, release, push, or publication operation was performed.

## Feature 020 verification - 2026-09-04

Feature 020 is integrated into `main` and remains separate from release
readiness. Named profiles now produce a searchable
connection picker before implicit startup resolution, with an explicit default
route and safe, bounded profile summaries. `Ctrl+K n` reaches the same picker
after a quiet session. Selection carries only an optional profile name through
the reducer, keeps resolved targets and credentials in runtime-only slots,
retains the editor and local result preferences, clears server-derived state,
and rejects late work from the previous connection generation.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked app::connection_picker --lib` | 5 passed |
| `cargo test --locked app::palette --lib` | 14 passed |
| `cargo test --locked app::update --lib` | 125 passed |
| `cargo test --locked app::discovery --lib` | 9 passed |
| `cargo test --locked ui::keymap --lib` | 28 passed |
| `cargo test --locked ui::layout --lib` | 81 passed |
| `cargo test --locked cli::interactive --lib` | 13 passed |
| `cargo test --locked --test native_boundary_contract` | 1 passed |
| `cargo test --locked --test documentation_matches_the_build` | 11 passed |
| `cargo test --locked --test cli_contract` | 46 passed |
| `cargo test --locked --lib` | 696 passed |
| `git diff --check` | Pass |

The focused evidence proves deterministic safe summaries, missing-field and
provider wording, bounded derived details, exclusion of password-shaped
unknown values and provider arguments, searchable picker construction, default
and profile choice transitions, quiet-session reset semantics, retained editor
and reading preferences, explicit-route detection, resolver and cloud-auth
boundaries, no-fallback refusal, active-keymap discovery, printable `n`
preservation, full and compact accessible rendering, documentation parity, and
unchanged plain and machine-output routes. The native-boundary check also
confirmed that the new pure picker layer contains no driver or FFI markers.

The authoritative `cargo --locked xtask verify` exited successfully. It passed
formatting, lints, API documentation, the complete 696-test library suite, 46
CLI-contract tests, 3 archive-helper tests, 4 cloud-identity tests, 11
documentation matches, 3 editor-contract tests, 2 keymap-contract tests, 1
native-boundary test, 2 password-prompt tests, 44 PostgreSQL integration tests,
80 release-contract tests, 7 release-note tests, 2 release-runtime tests, 1
release-schema test, 3 terminal-restoration tests, 7 workflow-contract tests,
and 5 xtask tests. The disposable PostgreSQL 18.4 plain and TLS fixtures
supplied live database evidence using synthetic credentials only.

The semantic Unix-socket integration gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. The workspace socket harness was
included and safely returned without a configured URI; that is not live socket
evidence. Manual confirmation in Warp, Windows Terminal, Linux terminals, SSH
and multiplexers, screen-reader use, reduced-motion and live-resize checks,
and live cloud-provider account routes remain unverified. Release readiness,
signing, provenance, publication, and owner authorization remain separate and
are not implied by this green local verifier. The disposable services were
torn down and `cargo xtask db status` reported `Not running.` No tag, signing,
release, push, or publication operation was performed.

## Feature 019 verification - 2026-09-04

Feature 019 is integrated into `main` and remains separate from release
readiness. The focused checks cover the bounded lexical
formatter, protected regions, cursor mapping, editor history, reducer,
discovery, keymap, renderer, plain mode, documentation, and machine-output
boundaries.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked query::format --lib` | 14 passed |
| `cargo test --locked app::editor --lib` | 23 passed |
| `cargo test --locked app::update --lib` | 121 passed |
| `cargo test --locked app::discovery --lib` | 9 passed |
| `cargo test --locked ui::keymap --lib` | 27 passed |
| `cargo test --locked ui::layout --lib` | 80 passed |
| `cargo test --locked cli::plain --lib` | 16 passed |
| `cargo test --locked --test documentation_matches_the_build` | 10 passed |
| `cargo test --locked --test cli_contract` | 45 passed |
| `cargo test --locked --lib` | 678 passed |
| `git diff --check` | Pass |

The focused evidence proves clause, predicate, list, join, nested-query,
operator, cast, array, parameter, custom-operator, numeric-exponent,
multiple-statement and idempotence behavior; exact protected strings,
identifiers, dollar bodies and nested comments; control-looking protected text;
empty and comment-only no-ops; every supported unterminated region refusal;
the inclusive 1 MiB bound; UTF-8-safe cursor mapping; one editor edit with
undo/redo and modified-state preservation; stale error-location invalidation;
active-keymap discovery; accessible outcome wording; plain pending-buffer
replacement; sanitized message-stream preview; and unchanged result stdout.

The authoritative `cargo --locked xtask verify` passed every gate that ran:
formatting, lints, API documentation, 678 library tests, 45 CLI-contract tests,
44 PostgreSQL integration tests against disposable PostgreSQL 18.4 plain and
TLS services, 3 terminal-restoration tests, 10 documentation matches, 4
cloud-identity tests, 2 keymap-contract tests, 3 editor-contract tests, 1
native-boundary test, 2 password-prompt tests, 80 release-contract tests, 7
release-note tests, 2 release-runtime tests, 1 release-schema test, 7
workflow-contract tests, and 5 xtask tests. The run exited successfully.

The semantic Unix-socket gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. Manual confirmation in Warp, Windows
Terminal, Linux terminals, SSH and multiplexers, screen-reader use, and
reduced-motion or live-resize hand checks remain unverified. The formatter's
local transformation does not prove terminal rendering on those platforms.
Release readiness, signing, provenance, publication, and owner authorization
remain separate and are not implied by this local verifier. The disposable
services were torn down and `cargo xtask db status` reported `Not running.` No
tag, signing, release, push, or publication operation was performed.

## Feature 018 verification - 2026-09-04

Feature 018 is integrated into `main` and remains separate from release
readiness. The focused checks below cover the bounded
transport, configuration, reducer, discovery, renderer, runtime, documentation,
and non-interactive boundaries.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked clipboard --lib` | 10 passed |
| `cargo test --locked config --lib` | 36 passed |
| `cargo test --locked app::update --lib` | 118 passed |
| `cargo test --locked app::discovery --lib` | 8 passed |
| `cargo test --locked ui::keymap --lib` | 26 passed |
| `cargo test --locked ui::layout --lib` | 79 passed |
| `cargo test --locked --test documentation_matches_the_build` | 9 passed |
| `cargo test --locked --test cli_contract` | 44 passed |
| `cargo test --locked --lib` | 652 passed |
| `git diff --check` | Pass |

The focused evidence proves exact OSC 52 framing and UTF-8 bytes, control-byte
containment, the inclusive 1 MiB bound, redacted payload and retained-cell
identity, opt-in and refusal paths, confirmation and cancellation, stale
selection rejection, filtered source-row identity, inspector and palette
discovery, printable `c` preservation, safe write failures, value-free
rendering, and no transport in plain, JSON, NDJSON, history, or export routes.

The authoritative `cargo --locked xtask verify` passed every gate that ran:
formatting, lints, API documentation, workspace tests, documentation tests,
652 library tests, 44 CLI-contract tests, 44 PostgreSQL integration tests, 3
terminal-restoration tests, 9 documentation matches, 4 cloud-identity tests,
2 keymap-contract tests, 3 editor-contract tests, 1 native-boundary test, 2
password-prompt tests, 80 release-contract tests, 7 release-note tests, 2
release-runtime tests, 1 release-schema test, 7 workflow-contract tests, and 5
xtask tests. Plain and TLS disposable PostgreSQL 18.4 services supplied the
database evidence. The run exited successfully with no failures.

The semantic Unix-socket gate remains a skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. Manual confirmation in Warp, Windows
Terminal, Linux terminals, SSH and multiplexers, screen-reader use, and
terminal clipboard acceptance remain unverified. The client deliberately cannot
infer acceptance from a successful write and flush. Release readiness, signing,
provenance, publication, and owner authorization remain separate and are not
implied by this local verifier. The disposable services were torn down and
`cargo xtask db status` reported `Not running.` No tag, signing, release, push,
or publication operation was performed.

## Feature 016 verification - 2026-09-04

Feature 016 is integrated into `main` and remains separate from release
readiness. It adds a pure bounded PostgreSQL JSON plan
model, a Results-pane tree, plain and analyzed plan actions, explicit analysis
confirmation, local selection and collapse state, stale-completion protection,
connection-loss recovery, and preserved ordinary result state.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` | Pass |
| `cargo test --locked query::plan --lib` | 7 passed |
| `cargo test --locked app::plan --lib` | 4 passed |
| `cargo test --locked app::discovery --lib` | 8 passed |
| `cargo test --locked app::update --lib` | 110 passed |
| `cargo test --locked ui::keymap --lib` | 25 passed |
| `cargo test --locked ui::layout --lib` | 77 passed |
| `cargo test --locked --test documentation_matches_the_build` | 8 passed |
| `cargo test --locked --test cli_contract` | 43 passed |
| `cargo test --locked --test postgres_integration --no-run` | Pass |
| `git diff --check` | Pass |

The focused evidence proves bounded parsing, truthful missing metrics, plan
preconditions, confirmation and cancellation, stale completion rejection,
ordinary-result preservation, local navigation, compact/narrow/ASCII/no-colour
rendering, key discovery, documentation contracts, and unchanged plain/JSON/
NDJSON/history boundaries.

The authoritative `cargo --locked xtask verify` passed every gate that ran:
formatting, lints, API documentation, workspace tests, documentation tests,
632 library tests, 43 CLI-contract tests, 44 PostgreSQL integration tests, 3
terminal-restoration tests, 8 documentation matches, 4 cloud-identity tests, 2
keymap-contract tests, 3 editor-contract tests, 1 native-boundary test, 2
password-prompt tests, 80 release-contract tests, 7 release-note tests, 2
release-runtime tests, 1 release-schema test, 7 workflow-contract tests, and 5
xtask tests. The run exited successfully.

The live plan evidence ran against disposable `postgres:18.4-alpine` plain and
TLS services. Plain EXPLAIN did not mutate a guarded UPDATE, analyzed SELECT
returned actual metrics, and the TLS plan ran on the encrypted session. The
fixtures were then removed with `cargo xtask db down`; they are disposable and
recreatable with `cargo xtask db up`. A subsequent `cargo xtask db status`
reported `Not running.`

The Unix-socket integration gate remains a semantic skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. Manual Windows/Linux terminal checks,
live resize, Warp rendering, screen-reader use, and a configured Unix-socket
server remain unverified. Release readiness, signing, provenance, publication,
and owner authorization remain separate and are not implied by this local
verifier. No tag, signing, release, push, or publication operation was
performed.

## Feature 015 verification - 2026-09-04

Feature 015 is integrated into `main` and remains separate from release
readiness. Focused checks cover the pure discovery model,
active keymap snapshot, reducer, palette, renderer, documentation, and the
machine-output boundary.

| Focused gate | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Pass |
| `cargo check --locked` | Pass |
| `cargo test app::discovery --lib` | 7 passed |
| `cargo test app::palette --lib` | 14 passed |
| `cargo test app::update --lib` | 103 passed |
| `cargo test ui::keymap --lib` | 24 passed |
| `cargo test ui::layout --lib` | 72 passed |
| `cargo test --test documentation_matches_the_build` | 7 passed |
| Guided-discovery CLI contract test | Pass |
| `git diff --check` | Pass |

The focused evidence proves that state-specific first-frame and empty-state
guidance, the five-item contextual footer, configured-key labels, intent search,
prerequisite wording, ASCII input cursors, filtered-empty recovery, and command
palette dismissal remain presentation-only. No discovery surface executes SQL,
reloads metadata, records history, writes files, transfers clipboard data, or
persists onboarding state. Plain, JSON, NDJSON, streaming export, history, and
terminal-restoration routes remain outside the discovery path.

The authoritative `cargo --locked xtask verify` passed every gate that ran. The
auto-discovered suite recorded 607 library tests, 43 CLI-contract tests, 41
PostgreSQL integration tests, 3 terminal-restoration tests, 7 documentation
matches, 4 cloud-identity tests, 2 keymap-contract tests, 3 editor-contract
tests, 1 native-boundary test, 2 password-prompt tests, 80 release-contract
tests, 7 release-note tests, 2 release-runtime tests, 1 release-schema test, 7
workflow-contract tests, and 5 xtask tests, with no failures. Disposable
`postgres:18.4-alpine` plain and TLS services supplied the passed database
evidence and were torn down afterward; `cargo xtask db status` reported
`Not running.`

The Unix-socket integration gate remains a semantic skip because
`IGNATIUS_TEST_PG_SOCKET_URI` is not set. Manual Windows/Linux terminal checks,
live resize, Warp rendering, screen-reader use, and a configured Unix-socket
server remain unverified. Release readiness, signing, provenance, publication,
and owner authorization remain separate and are not implied by this local
verifier.

## Feature 013 verification - 2026-09-04

The integrated source on `main` passed
`cargo --locked xtask verify` with the disposable PostgreSQL 18.4 plain and TLS
services running. The verification run was non-publishing and did not create a
release or tag; the later main integration is recorded above.

| Gate | Result |
| --- | --- |
| Formatting | Pass |
| Clippy with warnings denied | Pass |
| API documentation with warnings denied | Pass |
| Workspace tests | 772 passed, 0 failed |
| Library tests | 563 passed |
| CLI contract tests | 42 passed, including failed JSON and constraint diagnostics |
| PostgreSQL integration tests | 40 passed, including syntax and four constraint cases |
| Documentation tests | Pass |
| Database-backed tests | Pass for disposable plain and TLS PostgreSQL |
| Unix-socket integration | Skip: `IGNATIUS_TEST_PG_SOCKET_URI` is not set |

Focused mapper, editor, reducer, renderer, plain-mode, object-context, and JSON
checks are included in those results. The Unix-socket, Windows and Linux hand
terminal checks, screen-reader use, and Warp renderer behavior remain
unverified.

## Feature 014 verification - 2026-09-04

Feature 014 is integrated into `main` and remains separate from release
readiness. The focused checks below exercise the new grid
state and its boundaries. The authoritative verifier and disposable database
evidence are now complete for the available host environment.

| Focused gate | Result |
| --- | --- |
| `cargo check --locked` | Pass |
| `cargo test app::grid --lib` | 14 passed |
| `cargo test query::result --lib` | 10 passed |
| `cargo test postgres::session --lib` | 3 passed |
| `cargo test app::update --lib` | 100 passed |
| `cargo test app::palette --lib` | 13 passed |
| `cargo test ui::keymap --lib` | 23 passed |
| `cargo test ui::layout --lib` | 68 passed |
| `cargo test cli::output --lib` | 20 passed |
| `cargo test --test postgres_integration --no-run` | Pass |
| `git diff --check` | Pass after the final review |

The focused evidence proves local sorting is stable and reversible, selection
keeps source-row identity, filtering remains retained-row scoped, duplicate
column labels remain source-position safe, the last visible column is protected,
widths are bounded, available and unavailable type labels are distinct, frozen
wide views keep the selected column reachable, ASCII and no-colour output retain
meaning, hostile labels and cells cannot emit terminal controls, and machine
output is unchanged by result-view metadata. No focused check emitted an
`Effect::Execute` for a grid action.

The live row-bearing type-description test in `tests/postgres_integration.rs`
passed against disposable PostgreSQL 18.4 in both plain and TLS modes. It
returned `n`, `label`, and `active` as `int4`, `text`, and `bool`, while the
retained values stayed `2`, `ok`, and `NULL`; no second execution was required.

The final `cargo --locked xtask verify` passed formatting, lints with warnings
denied, API documentation, the complete auto-discovered suite, and documentation
tests. The suite reported 591 library tests and 210 integration or contract
cases without harness failures; the Unix-socket case remains a semantic skip,
not live evidence, because `IGNATIUS_TEST_PG_SOCKET_URI` is unset. The verifier
also marked the disposable plain and TLS PostgreSQL gates as passed.

Manual screen-reader use, live resize, Warp rendering, Windows/Linux hand
terminal checks, and a configured Unix-socket server remain unverified. Release
readiness, signing, provenance, publication, and owner authorization remain
separate and are not implied by this green local verifier.

## Previous green verification

Run on 2026-08-16 at committed HEAD `20bb3c3`, macOS 26.6.1 on Apple silicon,
rustc 1.97.1 (Homebrew), against `postgres:18.4-alpine` both plain and with TLS,
with `cargo xtask db up` running. 692 tests, and **one skip**: the Unix-socket
integration check, which needs `IGNATIUS_TEST_PG_SOCKET_URI` and a server
reachable over a socket, which the container does not publish. Everything else
ran. The count of skips is stated rather than the absence of failures, because
an earlier run in this same session reported these numbers with the database
down and the PostgreSQL suites had skipped rather than passed.

| Gate | Result |
| --- | --- |
| Formatting and clippy, `-D warnings` | Pass |
| Library tests | 513 passed |
| CLI contract tests | 38 passed |
| PostgreSQL integration tests | 38 passed, plain and TLS |
| Editor acceptance, reducer and pty | 3 passed |
| Password prompt, in a pty | 2 passed |
| Terminal restoration, in a pty | 3 passed |
| Documentation against the build | 6 passed |
| Cloud identity, against the TLS container | 4 passed |
| Release archive, native, core, notes and schema contracts | 3, 1, 71, 7 and 1 passed |
| CI, all jobs | Green on macOS, Windows and Linux |

Live evidence recorded in `docs/operations/verification.md`.

Separately, and not the same class of evidence: a statically linked x86-64
Linux binary built from `4bec4e3` was run on a bare Alpine container with
nothing installed, connected to PostgreSQL 18.4, and returned rows. From that
same artefact, three refusals and one success that matter:

- it refused a plain connection under `sslmode=verify-full` rather than
  downgrading;
- it opened a TLS session with a credential supplied by a provider program;
- it refused `sslmode=disable` for that provider without asking for the
  credential at all.

Those are the claims this feature rests on, made by something distributable
rather than by a test binary. A Windows binary exists from CI run
`31962001053` at the same revision and has done nothing but start and report
its own identity. No human has used either interactively yet.

Both are in `~/Downloads/ignatius-handoff-2026-08-16/` on the development
machine with their digests and a README, for hand-verification on 2026-08-17.

## What is proven, and by what

| Claim | Evidence |
| --- | --- |
| A query runs and renders | Integration tests, plus a pty capture of the client |
| A long statement is cancelled | Server confirms SQLSTATE 57014, in under a second |
| Results stay bounded | 5000 rows capped at 10 with the true count kept |
| An export stays bounded | 200,000 rows exported in 13 MB resident memory |
| An interrupted export keeps its rows | Subprocess test: exit 9, `.partial` file, count reported |
| verify-full checks the name | Refuses a certificate that does not cover the address used |
| verify-ca does not | Accepts that same certificate, against the same server |
| A client certificate authenticates | Connects as `cert_user` with no password at all |
| TLS is never silently dropped | A server refusing TLS exits 6, not 4 |
| Hostile values cannot drive the terminal | Escapes rendered as text, in values and object names |
| Hostile object names cannot alter SQL | A table named to break interpolation is listed and queried |
| Passwords never leak | Subprocess tests over failing connections |
| A failed transaction is reported | Read from the server, with ROLLBACK named as the way out |
| Plain mode emits nothing screen-reader-hostile | Subprocess test under `TERM=dumb`: no escape sequences at all |
| Plain mode still guards production | Subprocess test: a write to a production target is confirmed in words |
| Every action has a way in | A test over the list of actions rather than the list of keys |
| The documentation matches the build | A suite comparing keys, actions, profile fields and exit codes both ways |
| A typed password opens a session and is not echoed | pty test against the container: typed, connected, absent from the transcript |
| An export from the client says what it leaves out | Reducer test over a truncated and filtered result |
| A saved query's name can never escape its directory | Unit tests over separators, `..`, drive letters and control characters |
| A pipe is never asked for a password | Subprocess test with stdin closed: it exits 5 rather than waiting |
| A profile classified as production guards it | Subprocess test: the write is refused with no flag typed |
| A profile cannot hold a password | Subprocess test: refused by name, and the value is not echoed |
| A key binding that would do nothing is refused | Subprocess test: three broken files, each exiting 3 with what to fix |
| Dependencies are read in both directions | Integration test over a view and the table it reads |
| The tree's connection is separate and read-only | Integration test: two backend pids, and a write refused with SQLSTATE 25006 |
| An object's definition is what the server renders | Integration tests over a view, a function and a table |
| A hostile object name is safe to describe | Integration test: the definition is read, `orders` still exists |
| A credential never reaches the history file | Subprocess test: the statement runs, the file does not hold it |
| A paused session records nothing and says so | Subprocess test over a real session |
| The history file is the owner's alone | Subprocess test asserting 0600 after writing and after trimming |
| Colouring never alters the buffer | Property test rebuilding the text from its tokens |
| A buffer of any length can be navigated | Layout test: the window follows the cursor and the line numbers stay right |
| A deleted word comes back | Reducer test through the real key actions |
| A value is never abbreviated without recourse | The inspector renders it whole, wrapped, with its position stated |
| NULL, empty and the text NULL are distinguishable | Layout test asserting the words for each |
| Every documented exit code | Produced by a real invocation |

## Known gaps

These are real and none of them is hidden anywhere else:

1. **Windows and Linux are CI-verified, not hand-verified.** CI builds them and
   runs the unit, layout and CLI contract tests plus a startup smoke test on
   both. Nobody has yet opened the full-screen client on either platform and
   used it. Warp's own renderer and a live terminal resize are likewise
   unverified anywhere.
2. **Hosted database integration runs on Linux.** PostgreSQL 14-18 and the
   PostgreSQL 18 socket passed at remote main `52872ac`, rechecked on
   2026-09-04. The macOS and Windows CI jobs do not connect to a server.
   Newer local features have recorded macOS PostgreSQL 18.4 evidence and
   require a fresh candidate-source hosted matrix and native platform checks.
3. Every documented exit code now has a real producer with subprocess-level
   evidence, including 9 from an interrupted export.
4. **GSSAPI, Kerberos and Windows SSPI are unsupported**, and stay that way.
   ADR-0012 closed the libpq migration: the enterprise requirement that actually
   exists is Entra ID, which is a token over TLS and needs no driver capability
   this adapter lacks. If a real Kerberos requirement appears the decision
   reopens on the same terms.
5. **No OS credential store, by decision.** ADR-0011 is rejected. The routes are
   a password file, the environment, the connection string and the prompt, and
   `.pgpass` is shared with `psql`.
5a. **Live cloud authentication.** A configured provider exercised the
   token-over-TLS mechanism with disposable PostgreSQL. Live `entra`,
   `aws` and `gcp` acceptance requires controlled vendor accounts and
   databases. [Provider support](support/compatibility.md#cloud-identity-providers)
5b. **Windows CLI launch.** The account-free probes verified the Azure CLI
   x64 MSI fallback and the direct AWS CLI v2 MSI launch on hosted Windows
   Server 2025 x64. The stock GCP launch reported a missing program with the
   verified archive. Its bundled interpreter passed the shell-free version
   check. An automatic GCP route needs trusted discovery and a supportable
   startup contract.
   [Azure launch](#wave-78---launch-the-built-in-entra-provider-through-the-windows-msi---25-november-2026)
   [AWS launch](#wave-81---verify-the-installed-windows-aws-cli-launch---25-november-2026)
   [Google Cloud CLI launch](#wave-83---verify-google-cloud-cli-archive-launch-on-windows-x64---26-november-2026)
   [Bundled interpreter](#wave-84---check-the-bundled-google-cloud-cli-interpreter-directly---26-november-2026)
6. **No screen reader has been used with this.** `--plain` is built and proven
   to emit no escape sequences under `TERM=dumb`, which is the mechanical part.
   Whether it is pleasant with VoiceOver or NVDA is unknown, because neither has
   been driven by hand.
7. **Terminal restoration is proven automatically on Unix**, by tests that run
   owned real PTYs. Published `7d167a9` now has three actual Windows ConPTY control
   passes and partial Guard raw/mouse/buffer evidence. Its hidden-cursor
   capability check fails; calibration and full T055a acceptance remain open.
   Warp's own renderer and a live terminal resize have not been exercised by
   hand; the PTY runs use a forced size.
8. **The secret scan was previously scanning nothing.** It walks the commit
   range of a push, which the default shallow checkout could not resolve, so it
   reported no leaks after scanning zero bytes. Fixed on 2026-08-15 by fetching
   full history for that job. Every earlier green run of that gate should be read
   as "did not run".
9. **Main is protected by an active ruleset as of 2026-10-25.** The older
   2026-09-04 `protected: false` snapshot is superseded. Current required PRs,
   13 CI contexts and resolved threads are enforced without bypass actors;
   approvals are zero and strict up-to-date/code-owner approval are off. The
   three CodeQL contexts are absent despite the documented blocking gate.
   W13 has prepared the exact owner decision; no remote setting was changed.
10. **`rust-toolchain.toml` is inert on the development machine**, which uses a
   Homebrew rustc rather than rustup. This is an environment limitation, not a
   defect.
11. **Feature 005 editor is closed.** Enter routes to
    `Editor::insert_newline()` and every movement ends the undo coalescing run,
    both proven by tests confirmed to fail without the fix. The acceptance
    scenario in `tests/editor_contract.rs` is active: an eight-line statement is
    typed, corrected, navigated and run through the reducer, and the same
    journey runs through a real pty at 100 by 30. All three tests pass, along
    with the two focused keymap contracts.

## Decisions taken

- **Name**: Ignatius, confirmed 2026-08-15.
- **Driver**: `tokio-postgres` stays. ADR-0012 supersedes ADR-0009 on
  2026-08-16 and closes Feature 001a unimplemented: the enterprise requirement
  is Entra ID, which is a token presented as a password over TLS. The `unsafe`
  exception ADR-0009 granted is withdrawn, ADR-0010 is moot, and the binary
  stays self-contained.
- **Credential store**: rejected, ADR-0011, 2026-08-16.
- **Copying a value out**: OSC 52, off unless configuration turns it on, no new
  dependency. ADR-0013, 2026-08-16. Decided on the environment it will be used
  in: a Linux clipboard crate needs a display that WSL does not have, and
  Windows Terminal implements the write half of OSC 52 and deliberately not the
  read half.
- **Repository**: public at `tkomane/ignatius` since 2026-09-11, an owner
  decision taken to restore CI after the private Actions quota was exhausted.
  Route options remain in `docs/operations/release.md`; distribution beyond
  source is still deferred.

## Decisions still pending

1. **Trademark search and a domain**, before publishing only. Neither blocks
   development.
2. **Release trust choices in ADR-0008:** inventory/SBOM, signing identity and
   custody, provenance verification and retention. W11 prepares a concrete
   decision package before seeking the owner's choice.
3. **Public distribution/support and repository-governance actions:** W13
   prepares the routes and changes; W14 obtains authority for the exact
   candidate and external operation. Historical non-publishing authority is
   not a public release decision.

The credential-store, driver and initial clipboard decisions are closed.
Controlled provider accounts and native/assistive-technology access are
evidence dependencies, not reasons to reopen those decisions.

## Next actions, in order

1. **W08/W09:** complete installed Warp, Windows 11 Terminal, Linux desktop
   and applicable WSL journeys with a human operator. Capture VoiceOver and
   NVDA plain-mode evidence and measure first-use and daily-use journeys.
   Windows Guard restoration (W07-064 and 001 T055a) already has the 24-case
   native automated evidence. Foundation T051/T052 and Plain Mode T032/T033
   remain open for their respective hand-use scopes.
2. **W06:** obtain controlled Entra, AWS and GCP accounts and database access
   for the live authentication rows. Record each provider and platform separately.
3. **W05/W10:** use the merged `98327c5` PostgreSQL matrix as the current
   automated baseline. Repeat affected paths after Session or protocol changes.
   Reuse the W10-008 allocation boundary when specifying a wire limit for an
   observed problem. Any such change must account for PostgreSQL outcomes and
   streaming export compatibility.
4. **W11/W13, then W12/W14:** review release identity, trust, canonical evidence
   retention and distribution decisions before selecting and verifying the exact
   candidate. Feature 008 T033/T035 remain open. Signing, tagging and public
   release require explicit owner authority.
