# Compatibility

**Evidence reconciled on 2026-09-04.** This is the authoritative list of what
this build does and does not support. Where something is unsupported, the
program says so at the point of use rather than failing quietly. Individual
rows retain the date and evidence class that actually proved them.

## PostgreSQL server versions

The repository's declared support window is **14 through 18**. Review the
[upstream version policy](https://www.postgresql.org/support/versioning/)
before a release or support-window change; this declaration does not assert
which upstream minor version is current.

On 20 November 2026, upstream listed PostgreSQL 14.25 as its final PostgreSQL
14 release and recorded end of support on 12 November 2026. PostgreSQL 19.0
was released on 19 November 2026. For `v0.1.0`, the declared Ignatius
compatibility window remains **14 through 18** (all five digest-pinned and
tested in CI). PostgreSQL 14 is carried best-effort through `0.1.x` only and
is scheduled to be dropped in `0.2.0`; PostgreSQL 19.0 support is planned for
`0.2.0` once digest-pinned CI fixtures and matrix verification pass.
[PostgreSQL versioning policy](https://www.postgresql.org/support/versioning/)

**Hosted evidence: 14, 15, 16, 17 and 18**, through plain/TLS integration
contracts on Linux at source `52872ac` in
[CI run 33720098318](https://github.com/tkomane/ignatius/actions/runs/33720098318),
whose executed jobs were rechecked on 2026-09-04. Its PostgreSQL 18 Unix-socket
job also executed successfully. **Local evidence: PostgreSQL 14.24, 15.19,
16.15, 17.11 and 18.4 on macOS**, 53/53 plain/TLS integration tests on each
major against the integration branch on 2026-09-30 (see `docs/status/archive/2026-09.md`),
with an unconfigured socket gate. Fresh local checks on 25 October 2026 passed
155 scoped contracts per major over PostgreSQL 14.24, 15.19, 16.15, 17.11 and
18.6 using reviewed immutable fixtures on macOS arm64, including verified-TLS
parameter/privacy and session guards. Clean source was `e5389f7`, whose
application code matches the security candidate `f99fe75`. The latter also
passed a real PostgreSQL 18.6 socket test, three normal-quit PTY contracts and
the Rust 1.90 workspace check in Linux arm64 containers. See
[verification](../operations/verification.md#frozen-postgresql-and-linux-acceptance---2026-10-25)
for exact scope and retained evidence. These frozen results exclude subsequent
UI edits. The hosted baseline does not cover the newer local worktree;
rerun the applicable matrix against the source to be released. Native Windows
database and hand-terminal claims remain separate evidence requirements.

The structured JSON `EXPLAIN` workflow follows the PostgreSQL 14-18 plan shape:
one JSON envelope with a `Plan` root, ordered `Plans` children, planner cost
fields, and optional analysis metrics. Unknown server fields are ignored rather
than guessed. The local display is bounded at 1 MiB and 500 retained nodes.

## Known faults of 0.1.0-rc.5

The [release notes](../../release-notes/0.1.0-rc.5.md#known-limitations) list the faults that
can mislead you or stop a common task. These are the others that we know of and that you can
meet in use. None is known to change data in your database by itself.

**Connecting**

- `PGOPTIONS` with a setting other than the time limits, `search_path` and read-only is
  refused.
- An unescaped colon in a `.pgpass` password is accepted. `psql` cuts the password there.
- An empty `PGCONNECT_TIMEOUT` counts as not set. `psql` refuses it.
- On Windows, the Azure CLI is found only from Microsoft's installer, and `gcloud` only from
  Google's own package.
- `pool-stats` cannot read the admin console of PgBouncer. Connect it to a database.
- The warning about a `SET` behind a pooler does not see what a function or `DO` block sets.
- A password written in an unusual place can still show in a message.
  [What is not recognised](../security/data-handling.md#redaction-boundary)

**SQL and `psql`**

- With `standard_conforming_strings` off, sending, highlighting and formatting still read
  the text as if it were on. [Details](#differences-from-psql)
- `a[low:high]` asks for a parameter `:high`. Write `a[low : high]`.
- Format writes `- a` for `-a`. The meaning stays.
- In plain mode on production, a mistyped word such as `SELEC` is called a write.
- After a fault in the part that reads its input, plain mode says so and ends with exit code
  `0`.
- "Strip comments" keeps a comment that stands inside a text continued over several lines.

**Reports and commands**

- `audit`, `diagram`, `growth` and `partition` give an empty report for
  `--schema information_schema` and `pg_catalog`.
- `seed --insert` can fail, and rolls back, for a `CHECK` constraint, for a text primary key or
  another unique column that is no integer key, and for a unique constraint on foreign keys
  beside the primary key. [Details](#synthetic-seed-writes)
- The notices of `seed`, such as a table that gets fewer rows, do not show on its screen in the
  workbench.
- `diagram` marks a column that a unique index only includes, or one of several columns that are
  unique together, with `UQ`.
- `index-advisor`, and `snapshot capture` without `--schema`, can fail with exit code `7` when
  someone drops a table or an index at the same moment.
- `docs` in Mermaid draws a foreign key with a unique index as "many".
- `ddl` writes an index that was made with `ON ONLY` as an ordinary one.
- `snapshot` reads at most 500 tables. It says `INCOMPLETE` when there are more.
- `snapshot` lists a foreign key to a partitioned table again for each of its partitions.
- `browse --after` refuses a text key that holds a comma. This is fixed after 0.1.0-rc.5.
- `analytics` leaves `NaN` out of the mean and the percentiles.
- A `restore-drill` that is killed leaves its scratch database behind.
- An `export` that is killed can miss up to 64 KiB of received rows in its `.partial` file.
  `Ctrl+C` writes them.

**Workbench**

- After `kill -9` or a crash, the recovered text can lack what you typed in the last two
  seconds.
- An import cannot be cancelled on the import screen while it runs.
- When only the second connection, which reads the object tree, ends, the header does not say
  so. Screens such as Server activity then show an error, also when you open them again. Connect
  again with `Ctrl+K n`.
- A `WHERE` drafted from a results filter compares as the type does, so `1` also finds `1.0`.
- A statement that you draft from a result row is written at the cursor, also behind other text
  on the same line.
- The Pub/Sub screen uses only the channel `events`.
- The object tree keeps procedures, aggregates and window functions in the group
  `functions`. The row of each one says what it is.
- The preview of the test data generator starts at the first table, not at the selected one.
- A click in the empty space after the last column of the results selects nothing.

**Looks**

- Tables of `browse`, `analytics` and some reports and lists do not line up with wide
  characters, such as Japanese.
- A tab in pasted SQL is shown as `\t`, and a tab as delimiter as nothing in the import screen.
- In a window of about 42 columns, the keys at the bottom are cut off.
- In a terminal that does not draw dim text, `NULL` and the text `[null]` look the same.
- An unknown `theme` in the configuration gets a message that names only four of the nine.
- Box drawing is used when any of `LC_ALL`, `LC_CTYPE` and `LANG` says UTF-8, also when the
  first one that counts does not.

## What a report cannot see

PostgreSQL gives no answer in some cases. Ignatius shows `unknown`, `-` or `?`
then, and `null` in JSON, never zero.

- **Sessions and statements of other roles.** A role sees what its own sessions
  do. `pg_read_all_stats` shows the rest. Without it:
  - `activity` lists the other sessions of the database with their process and
    role, but not their state, age, wait or query, and says how many there are.
    Lock chains still name the session that blocks.
  - `pool-stats` counts them as connections, and in no state. A parallel or
    replication worker of another role cannot be told from a client then, and is
    counted too.
  - `profile-queries` has no text or identifier for their statements.
  - `maintain progress` has no phase, table or progress for their operations.
  - `wal-stats` has no state or lag for a standby.
- **Counters the version does not have.** `pg_stat_bgwriter` stopped counting the
  buffers that backends write in PostgreSQL 17. The WAL write and sync times are
  measured only with `track_wal_io_timing` on. PostgreSQL 18 keeps them in
  `pg_stat_io`, and `wal-stats` reads them there.
- **Other databases.** `wal-stats` names the oldest table, and `maintain progress`
  the table it works on, only in the connected database.
- **Objects dropped while a report reads them.** They are left out. When PostgreSQL
  raises an error instead of giving no answer, the catalogue is read again, up to 10
  times. An object that is missing twice in a row is damage to the catalogue, and the
  report ends with the error. Your own statements are never sent again.
- **A part that failed.** When one of the queries behind `index-advisor`,
  `wal-stats` or `pool-stats` fails, the rest is still shown. That part reads
  `Not available` with the reason. In JSON it is `null`, and `not_available`
  gives the reason.

## What a report judges, and how

- **`index-advisor`, redundant indexes.** An index is called redundant only when
  another usable one on the same table has the same access method and `WHERE`
  condition, and starts with the same keys: column or expression, operator class,
  collation and sort order. Its `INCLUDE` columns must be in the other one too.
  Only a B-tree can cover a shorter one. An index that is unique, backs a
  constraint, is the replica identity or belongs to a partitioned index is never
  in the list, used or not. `UNUSED` counts scans on this server since its
  statistics began. A standby counts its own. An index that a foreign key needs is
  not listed as `UNUSED`, unless another one that stays supports the key.
- **`index-advisor`, bloat.** The estimate compares the size of a B-tree with that
  of a fresh one, from the row count, the fillfactor and the column widths that
  `ANALYZE` measured. Without those widths there is no estimate, and the report
  says how many indexes that concerns.
- **`index-advisor`, foreign keys.** An index supports a foreign key when it
  begins with its columns in any order. A partial index does only when it leaves
  out nothing but `NULL`. Partitions are listed one by one.
- **`audit`.** It lists the grants on tables, partitioned and foreign tables, views and
  materialized views, with `MAINTAIN` from PostgreSQL 17 on. A grant on single columns
  stands beside them as `SELECT (email, phone)`, in the text, in JSON and in the script
  that the screen drafts. Grants on schemas, sequences, functions and the rest are not
  in it.
- **`audit`, `diagram`, `growth` and `partition`** leave out the schemas that belong to
  PostgreSQL. `--schema` with `information_schema` or a name that begins with `pg_` is
  refused with exit code `2`.
- **`profile-queries`.** PostgreSQL picks the first `--limit` statements, at most
  200, by the chosen order and after `--min-calls`. The totals are those of the
  statements shown.
- **`mask-rules`.** It judges columns by name and reads no values, so a column with
  another name is not found. It lists the columns of every table, also those that
  the role may not read. The e-mail rule keeps the domain, and the first two
  characters of a name of four or more. Anything that is no plain address becomes
  `***`. `--format sql` makes each view in the schema of its table.
- **`browse`.** Each row is on exactly one page while the table does not change,
  whatever the sort. Paging needs a primary key, so a view shows only its first
  page. `--after` takes the key of the last row, and with `--sort` that row must
  still exist. The `next_cursor` and `prev_cursor` lines of `table` and `plain` hold the
  flags to add, quoted for bash and zsh. Paging is refused when `extra_float_digits` or `DateStyle` makes
  the session round a value it would continue from.
  For a single-column key, a single `--after` keeps any commas in the value. For a
  composite key, join the values with commas or repeat `--after` once per value;
  repeat `--after` when a value in a composite key holds a comma.
  A table with inheritance children can hold one key several times. Its cursor also
  has `tableoid` and `ctid`, and `--after` takes all of them, as in
  `--after '2,16400,(0,1)'`. When the key holds a comma on such a table, pass each
  value with its own `--after` (the trailing `,tableoid,(block,item)` is also split
  from a single `--after`). The key alone is refused when several rows have it. Before
  PostgreSQL 18 a child row can have no key: write it as `null`. A role with `SELECT`
  on the columns but not on the table cannot read `tableoid` and `ctid`. It pages by
  the key, and gets no cursor where several rows share it or it is `NULL`. An `UPDATE` moves a row to
  another `ctid`. In a foreign child whose rows have no `ctid`
  of their own, rows with the same key can still be missed.
- **`maintain`.** PostgreSQL skips a table that the role may not maintain, or a
  view, with only a warning. If you named it, the exit code is `7`. For the whole
  database it is `0`, and the message says that tables were skipped. `--output` and
  `--format json` work only with `progress` and are refused with exit `2` elsewhere.

## Authentication

| Method | Status |
| --- | --- |
| SCRAM-SHA-256 | Supported and tested |
| `password` (cleartext over the connection) | Supported by the driver, untested here |
| `trust` | Supported |
| Certificate | Supported and tested, with `sslcert` and `sslkey` |
| GSSAPI, Kerberos, SSPI | Not supported, and not planned. See ADR-0012 |
| Cloud token authentication | Supported. Mechanism proven against a real server; see the table below for what has been proven per cloud |

### Cloud identity providers

A cloud identity provider obtains a short-lived token by running that cloud's
own command-line tool, and presents it as the password. Named with `--auth` or
with `auth` in a profile. The transport must be encrypted: a target whose
`sslmode` would permit a plain connection is refused **before** the token is
requested, because a bearer token is usable by whoever sees it.

| Provider | Tool it runs | Mechanism | Live evidence |
| --- | --- | --- | --- |
| `entra` | `az account get-access-token --resource-type oss-rdbms` | Proven | None yet |
| `aws` | `aws rds generate-db-auth-token` | Proven | None yet |
| `gcp` | `gcloud sql generate-login-token` | Proven | None yet |
| Your own | Whatever `[auth.providers]` says | Proven | Not applicable |

The mechanism covers launching a provider, reading its token and presenting
it over required TLS. A configured provider exercised that route end to end
on a disposable PostgreSQL server. The live column records authentication
against each vendor's own PostgreSQL service, which requires controlled
accounts and databases. The built-in commands follow vendor documentation
checked on 2026-08-16. The installed-launch checks below cover the specified
Windows packages and runner.

The `aws` provider needs a region, which its own tool resolves from the
environment and from AWS configuration. When it cannot, the failure says so.

A provider's command is run directly, never through a shell. `{host}`, `{port}`,
`{user}` and `{database}` are substituted as whole arguments.

A successful provider must supply its complete standard output within 1 MiB
before whitespace trimming or JSON extraction. A larger stream causes an
authentication refusal. On failure, the client reports the exit status and
redacts complete standard error up to 64 KiB. If standard error exceeds that
limit, the diagnostic explains that it was discarded. Both output streams
continue draining through the existing provider timeout.

An exact name in `[auth.providers]` replaces the built-in of the same name.
Connection details use the selected entry at startup and after a profile
switch. A configured provider shows its executable and output format, with
arguments hidden and a lifetime defined by the provider.

On Windows, the built-in `entra` provider tries a native `az` first. Microsoft's
packages and `pip` install only a batch file, so the client then goes through the
absolute directories on PATH in order and starts the Python of the first Azure CLI:

| Azure CLI from | Launcher on PATH | Python that is started |
| --- | --- | --- |
| Microsoft's installer (MSI) | `wbin\az.cmd` | `python.exe` one directory up |
| Microsoft's ZIP package | `bin\az.cmd` | `python.exe` one directory up |
| `pip` in a virtual environment | `Scripts\az.bat` | `python.exe` in `Scripts` |
| `pip` | `Scripts\az.bat` | `python.exe` one directory up |
| `pip install --user` | `Scripts\az.bat`, with the package in `site-packages` beside `Scripts` | the first `python.exe` in an absolute directory on PATH |

The batch file itself never runs, and the timeout and TLS requirement stay the same.
Python ignores its own environment variables, such as `PYTHONPATH` and `PYTHONHOME`,
and imports nothing from the current directory. An `az.cmd` or `az.bat` without such
a Python, such as a package manager's shim, is passed over. When nothing else is
found, the message names it.

On Windows Server 2025 x64, the account-free probe confirmed that the
automatic launcher reported the registered Azure CLI MSI version `2.93.0`
with `version --output json`. Bare `az` reported a missing program on the
same MSI search path. That was the launcher for the MSI only, before it covered the
other layouts. Their directories and commands come from Microsoft's build scripts and
from the `azure-cli` 2.94.1 package on PyPI. No real ZIP or `pip` installation was
started on Windows, and live Entra PostgreSQL authentication remains unverified. [Hosted Windows fallback probe](https://github.com/tkomane/ignatius/actions/runs/45695897697/job/139493085072)

On Windows Server 2025 x64 image `20261116.315.1`, the built-in `aws`
provider directly launched the standard AWS CLI v2 MSI's `aws.exe`.
The account-free `--version` result `2.40.3` matched registered MSI
`2.40.3.0`. Live RDS or Aurora IAM authentication requires a controlled
database test. [Hosted Windows AWS launch probe](https://github.com/tkomane/ignatius/actions/runs/45705066295/job/139524815561)

On Windows, the built-in `gcp` provider tries a native `gcloud` first. Google's
package has only a `gcloud.cmd`, so the client then looks for the first absolute
directory on PATH that holds `gcloud.cmd` and has `lib/gcloud.py` next to it, as
Google's `bin` folder does. It starts that script directly, with the interpreter in `CLOUDSDK_PYTHON` or else
the one that the package brings, and keeps the same timeout and TLS requirement.
A `gcloud.cmd` on its own, such as a package manager's shim, is passed over. The
client does not search for another Python, as `gcloud.cmd` does, and does not use
`CLOUDSDK_PYTHON_ARGS` or `CLOUDSDK_ENCODING`. `CLOUDSDK_PYTHON` must name a
`python.exe`: a batch file is refused.

On Windows Server 2025 x64 image `20261213.340.1`, with Google's bundled-Python
archive `594.0.1` on PATH, the plain launch still reported a missing program and
the built-in provider ran its whole command. Google's CLI printed the synthetic
token that the check gave it. With nobody signed in, `ignatius query --auth gcp`
passed on its refusal and exited `5`. Google's installer, other versions of the
package and a live Cloud SQL IAM sign-in remain unverified.
[Hosted Windows Google Cloud CLI check](https://github.com/tkomane/ignatius/actions/runs/52235549425/job/161532925229)

Credentials may come from a connection URI, a libpq keyword string, `PGPASSWORD`,
a `.pgpass` password file, or the prompt: when the server asks for a password and
none was found, both the full-screen client and plain mode ask for one, without
echoing it, and try again. Neither asks unless there is a terminal at both ends,
so a script fails rather than hanging. The OS credential store is rejected by
ADR-0011, and a connection profile never holds a password.

A password file that is readable by anyone but its owner is **not used**, and the
client says so and gives the `chmod` that fixes it. A file that is found but
matches nothing is also reported, because a password file that is quietly not
helping looks exactly like one that is.

## Transport security

| `sslmode` | Status |
| --- | --- |
| `disable` | Supported |
| `allow`, `prefer` | Supported, treated as `prefer`. No identity guarantee |
| `require` | Supported. Encryption only, no certificate verification |
| `verify-ca` | Supported. Chain checked, host name deliberately not |
| `verify-full` | Supported. Chain and host name both checked |

Trust roots come from the operating system unless `sslrootcert` is given, in
which case that root **replaces** the system store rather than adding to it,
which is what libpq does and what pinning an internal authority means.

Client certificates are supported through `sslcert` and `sslkey`. Both must be
given together; one without the other is refused rather than half-applied.
Encrypted private keys are not supported yet and say so.

Every one of these is tested against a server that really speaks TLS: verify-full
succeeding on a matching name, verify-full refusing a name mismatch, verify-ca
accepting that same mismatch, an untrusted chain being refused, and a client
certificate authenticating with no password at all.

Defaults: remote hosts get `verify-full`; loopback and Unix sockets get `prefer`,
decided from the literal address and never guessed from a name. A TLS failure is
never retried without TLS. The state shown is read back from `pg_stat_ssl`, and
is shown as unknown when that view is not readable.

**Post-quantum key exchange.** On TLS 1.3 the client offers the hybrid
`X25519MLKEM768` group first and falls back to a classical group when the server
does not offer it. PostgreSQL does not offer it by default: it needs PostgreSQL
18 built against OpenSSL 3.5 or later and `ssl_groups` set to include
`X25519MLKEM768`. Certificates stay classical. Hosted evidence for older servers
is only that they still connect. See
[ADR-0004](../architecture/decisions/0004-tls-and-trust.md).

**Negotiated key exchange group.** The connection details, the plain connection
summary and the `--check` report name the group a session actually negotiated, for
example `TLS TLSv1.3 verify-full X25519MLKEM768`, and call it post-quantum only
when that group is. It is read from the client's own TLS 1.3 handshake, because
`pg_stat_ssl` has no column for it. A TLS 1.2 session, a handshake that reported
no group, or a server that does not report `TLSv1.3` shows the group as not read
back, which is neither a claim of classical nor of post-quantum. Behind a proxy
that ends TLS the group describes the leg to the proxy.

## Connection parameters

**Applied**: `service`, `passfile`, `host`, `port`, `dbname`, `user`, `password`,
`sslmode`, `target_session_attrs`, `application_name`, `connect_timeout`,
`statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`,
`search_path`, and the part of `options` described
[below](#server-options-and-refused-parameters).

`connect_timeout` is a whole number of seconds, as in libpq. `0` or a negative number
waits without a limit, and anything else, such as `10s`, is refused. The same goes for
`PGCONNECT_TIMEOUT`, also when it is set but empty.

`target_session_attrs` follows the libpq vocabulary (`any`, `read-write`,
`read-only`, `primary`, `standby`) across CLI (`--target-session-attrs`),
URI/keyword connection strings (`target_session_attrs`), `pg_service.conf`,
`PGTARGETSESSIONATTRS`, and profile configuration (`target-session-attrs`).
After session bootstrap, Ignatius verifies `transaction_read_only` and
`pg_is_in_recovery()` directly on PostgreSQL; mismatched sessions fail with a
connection error and are never silently downgraded or retried. Internal
object-tree connections clear `target_session_attrs` back to `any` and enforce
their own read-only transaction posture.

`statement_timeout`, `lock_timeout`, and `idle_in_transaction_session_timeout`
accept `0` / `0ms` / `0s` (explicitly disabled via `SET ... = 0`), integer
seconds (for example `30`), or a positive duration ending in `ms`, `s`, `m`, or
`h` up to 24 hours (`86400s`). Precedence from highest to lowest is
`--statement-timeout` / `--lock-timeout` / `--idle-in-transaction-session-timeout`,
URI or keyword/service `statement_timeout` / `lock_timeout` /
`idle_in_transaction_session_timeout`, profile `statement-timeout` /
`lock-timeout` / `idle-in-transaction-session-timeout`, and global
`[connection]` defaults (`statement-timeout-seconds` / `lock-timeout-seconds` /
`idle-in-transaction-session-timeout-seconds`, with `statement_timeout` also
falling back to `[query] statement-timeout-ms` when unset). On PostgreSQL
session startup Ignatius enforces configured values with integer-millisecond
`SET statement_timeout = <ms>`, `SET lock_timeout = <ms>`, and
`SET idle_in_transaction_session_timeout = <ms>`. Internal object-tree
connections apply their own bounded metadata timeouts (`30s` statement timeout
and `5s` lock timeout) without inheriting user
`idle_in_transaction_session_timeout`.

A command that runs your own work sets no statement limit of its own: `query`,
`import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse`,
`plan-diff`, `restore-drill`, `maintain`, `run-routine` and `sync`. With nothing
configured, the limit of the server, database or role applies.
`connect-timeout-seconds` limits connecting, and never a statement.

Other commands set a limit when the flag, connection string, profile and
`[connection]` give none. They do not read `[query]`:

- **30 seconds, to read the catalogue or statistics**: `activity`, `audit`,
  `cluster`, `ddl`, `diagram`, `diff`, `docs`, `growth`, `partition`,
  `replication`, `snapshot`, `migrate status`, `migrate plan`, `migrate verify`,
  `migrate apply --dry-run`, `profile-queries`, `index-advisor`, `wal-stats`,
  `pool-stats` and `mask-rules`.
- **30 seconds, for short statements**: `listen`, `notify` and `seed`.
  `profile-routine` also calls the routine once, for 10 seconds at most, and its
  report says when that call was cut off.

`--statement-timeout` replaces the 30 seconds, and `0` means no limit.
`plan-history capture` always holds each of its statements to 10 seconds.

Behind a [connection pooler](#connection-poolers) that shares server sessions, none
of these limits is set for the session.

**Multi-host failover**: `host` and `port` accept libpq-style comma-separated
lists (`host1,host2` and `port1,port2`, or `postgres://user@h1:5432,h2:5433/db`,
including bracketed IPv6 `[::1]:5432,[::1]:5433`) across URIs, keyword/value
strings, `pg_service.conf`, `PGHOST`/`PGPORT`, CLI `--host`, and profiles up to
16 endpoints (`MAX_ENDPOINTS`). One port applies to all hosts; multiple ports
must match the host count. If any candidate host is non-local, default `sslmode`
is `VerifyFull` (`verify-full`). Candidates are tried sequentially in order alongside
`target_session_attrs`, re-consulting `.pgpass` per endpoint when no explicit
password was supplied, never downgrading TLS and never retrying once a session
succeeds. The active session and any object-tree connection bind to the actual
connected endpoint; total failure reports every attempted endpoint and its
redacted reason. Active `statement_timeout`, `lock_timeout`, and
`idle_in_transaction_session_timeout` bounds also surface in the connection
picker, **Connection and auth details**, and `ignatius doctor`. Inside the TUI,
`set-statement-timeout`, `set-lock-timeout`, and `set-idle-in-tx-timeout` update
the live session timeout (`0..=24h`) with `SHOW` read-back in `Autocommit` when
not busy, and `toggle-read-only` switches session `READ ONLY` /
`READ WRITE` in `Autocommit` (requiring explicit confirmation before switching
off read-only on `[PROD]`, and reporting server/replica read-only enforcement
honestly via `pg_is_in_recovery()`). Additionally, in `Autocommit`,
`set-session-isolation` updates `SET SESSION CHARACTERISTICS AS TRANSACTION
ISOLATION LEVEL` with `SHOW default_transaction_isolation` read-back, and
`begin-transaction-isolation` executes `BEGIN ISOLATION LEVEL <LEVEL>` (`Read
Committed`, `Repeatable Read`, `Serializable`) with `SHOW transaction_isolation`
read-back without mutating the editor draft or recording into history. Active
elevated transactions display `[iso: RR]` or `[iso: SER]` in the header, and
read-only **Connection details** surfaces compact `Backend` (`PID ...`),
conditional `Transaction`, and `Isolation` rows. `set-session-timezone` and
`set-application-name` validate IANA/POSIX time zones (`MAX_TIMEZONE_BYTES =
128`) and printable-ASCII names (`MAX_APPLICATION_NAME_BYTES = 63`, or empty /
`default` / `reset` to `RESET`), execute parameterized `pg_catalog.set_config`
with `SHOW` read-back under `user_sql_gate`, and surface `Time zone` and `App
name` rows in **Connection details**. `set-session-role` (`<= 63` byte role
name or empty/`none`/`default`/`reset` to `RESET ROLE` with `SELECT
current_user::text` read-back) and `set-work-mem` (`64kB..=16GB` normalized
across `kB`/`MB`/`GB` or empty/`default`/`reset` to `RESET work_mem` with
`SHOW work_mem` read-back) operate under the same `user_sql_gate` guard and
surface conditional `Effective role` and `work_mem` rows in **Connection details**.
`set-session-jit`, `set-enable-seqscan`, `set-enable-indexscan`,
`set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`,
`set-enable-hashjoin`, `set-enable-nestloop`, `set-enable-bitmapscan`,
`set-enable-mergejoin`, `set-enable-material`, `set-enable-memoize`,
`set-enable-incremental-sort`, `set-enable-gathermerge`,
`set-enable-parallel-hash`, `set-enable-partition-pruning`,
`set-enable-parallel-append`, `set-enable-partitionwise-join`,
`set-enable-partitionwise-aggregate`, `set-parallel-workers`,
`set-join-collapse-limit`, `set-from-collapse-limit`, `set-geqo-threshold`,
`set-enable-tidscan`, `set-enable-async-append`, `set-geqo`,
`set-default-statistics-target`, `set-plan-cache-mode`, `set-constraint-exclusion`,
`set-parallel-leader-participation`, `set-hash-mem-multiplier`,
`set-cpu-tuple-cost`, `set-cpu-index-tuple-cost`, `set-cpu-operator-cost`,
`set-parallel-setup-cost`, `set-parallel-tuple-cost`,
`set-jit-above-cost`, `set-jit-inline-above-cost`,
`set-jit-optimize-above-cost`,
`set-min-parallel-table-scan-size`, `set-min-parallel-index-scan-size`,
  `set-cursor-tuple-fraction`, `set-geqo-effort`, `set-jit-expressions`,
  `set-jit-tuple-deforming`, `set-geqo-selection-bias`, `set-geqo-seed`,
  `set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`,
  `set-extra-float-digits`, `set-client-min-messages`,
  `set-quote-all-identifiers`, `set-check-function-bodies`, `set-row-security`,
  `set-datestyle-order`, `set-parallel-maintenance-workers`,
  `set-effective-io-concurrency`, `set-vacuum-cost-delay`,
  `set-maintenance-work-mem`, `set-effective-cache-size`, `set-seq-page-cost`,
  and `set-random-page-cost` validate boolean aliases
  (`on`/`off`/`true`/`false`/`yes`/`no`/`1`/`0`), enum options
  (`plan_cache_mode`: `auto`/`force_generic_plan`/`force_custom_plan`;
  `constraint_exclusion`: `partition`/`on`/`off`; `synchronous_commit`:
  `on`/`off`/`local`/`remote_write`/`remote_apply`; `bytea_output`:
  `hex`/`escape`; `intervalstyle`:
  `postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`;
  `client_min_messages`:
  `debug5`/`debug4`/`debug3`/`debug2`/`debug1`/`log`/`notice`/`warning`/`error`), integer bounds
  (`-15..=3` via `MIN_EXTRA_FLOAT_DIGITS..=MAX_EXTRA_FLOAT_DIGITS`, `0..=64` via
  `MAX_PARALLEL_WORKERS_PER_GATHER`, `1..=1000` via
  `MIN_JOIN_COLLAPSE_LIMIT..=MAX_JOIN_COLLAPSE_LIMIT` and
  `MIN_FROM_COLLAPSE_LIMIT..=MAX_FROM_COLLAPSE_LIMIT`, `2..=1000` via
  `MIN_GEQO_THRESHOLD..=MAX_GEQO_THRESHOLD`, `1..=10` via
  `MIN_GEQO_EFFORT..=MAX_GEQO_EFFORT`, and `1..=10000` via
  `MIN_DEFAULT_STATISTICS_TARGET..=MAX_DEFAULT_STATISTICS_TARGET`), PostgreSQL memory sizes
  (`1MB..=64GB` for `maintenance_work_mem`, `1MB..=1024GB` for
  `effective_cache_size`, and `0` or `8kB..=64GB` for
  `min_parallel_table_scan_size` / `min_parallel_index_scan_size`, normalized across `kB`/`MB`/`GB`), or finite
  `cursor_tuple_fraction` (`0.0..=1.0` via
  `MIN_CURSOR_TUPLE_FRACTION..=MAX_CURSOR_TUPLE_FRACTION`),
  `geqo_selection_bias` (`1.5..=2.0` via
  `MIN_GEQO_SELECTION_BIAS..=MAX_GEQO_SELECTION_BIAS`),
  `geqo_seed` (`0.0..=1.0` via `MIN_GEQO_SEED..=MAX_GEQO_SEED`),
  `seq_page_cost` / `random_page_cost` (`0.1..=100.0`), `hash_mem_multiplier`
(`1.0..=1000.0` via `MIN_HASH_MEM_MULTIPLIER..=MAX_HASH_MEM_MULTIPLIER`),
`cpu_tuple_cost` (`0.0..=100.0` via `MIN_CPU_TUPLE_COST..=MAX_CPU_TUPLE_COST`),
`cpu_index_tuple_cost` (`0.0..=100.0` via
`MIN_CPU_INDEX_TUPLE_COST..=MAX_CPU_INDEX_TUPLE_COST`), `cpu_operator_cost`
(`0.0..=100.0` via `MIN_CPU_OPERATOR_COST..=MAX_CPU_OPERATOR_COST`),
`parallel_setup_cost` (`0.0..=1000000.0` via
`MIN_PARALLEL_SETUP_COST..=MAX_PARALLEL_SETUP_COST`), `parallel_tuple_cost`
(`0.0..=100.0` via `MIN_PARALLEL_TUPLE_COST..=MAX_PARALLEL_TUPLE_COST`),
`jit_above_cost` (`-1` or `0.0..=10000000.0` via
`MIN_JIT_ABOVE_COST..=MAX_JIT_ABOVE_COST`), `jit_inline_above_cost` (`-1` or
`0.0..=10000000.0` via
`MIN_JIT_INLINE_ABOVE_COST..=MAX_JIT_INLINE_ABOVE_COST`), and
`jit_optimize_above_cost` (`-1` or `0.0..=10000000.0` via
`MIN_JIT_OPTIMIZE_ABOVE_COST..=MAX_JIT_OPTIMIZE_ABOVE_COST`, plus empty/`default`/`reset` to `RESET`), execute parameterized
`pg_catalog.set_config` with `SHOW` read-back under `user_sql_gate`, and surface
`JIT`, `Seq scan`, `Index scan`, `Index-only scan`, `Sort`, `Hash agg`,
`Hash join`, `Nested loop`, `Bitmap scan`, `Merge join`, `Materialize`,
`Memoize`, `Incremental sort`, `Gather merge`, `Parallel hash`,
`Partition pruning`, `Parallel append`, `Partitionwise join`,
`Partitionwise agg`, `TID scan`, `Async append`, `GEQO`, `Stats target`,
`Plan cache mode`, `Constraint excl`, `Parallel leader`, `Hash mem mult`,
`CPU tuple cost`, `CPU idx cost`, `CPU op cost`, `Par setup cost`,
`Par tuple cost`, `JIT above cost`, `JIT inline cost`, `JIT opt cost`,
`Min par table`, `Min par index`, `Cursor fraction`, `GEQO effort`,
`Parallel workers`, `Join collapse`, `From collapse`,
`GEQO threshold`, `Maint work_mem`, `Effective cache`, `Random page cost`, and
`Seq page cost` rows in **Connection details** (highlighted with
`Token::Warning` when default-on booleans including `enable_tidscan`,
`enable_async_append`, `geqo`, and `parallel_leader_participation` are `off`,
partitionwise defaults are `on`, workers are `0`, join/FROM collapse limit is
non-`8`, GEQO threshold is non-`12`, default statistics target is non-`100`,
`plan_cache_mode` is non-`auto`, `constraint_exclusion` is non-`partition`,
`hash_mem_multiplier` is outside PostgreSQL defaults `1`/`2`, `cpu_tuple_cost` is
non-`0.01`, `parallel_setup_cost` is non-`1000`, `parallel_tuple_cost` is
non-`0.1`, `jit_above_cost` is non-`100000`, random page cost
is non-`4`, or seq page cost is non-`1`).

**Date style, maintenance workers, IO concurrency and vacuum delay**:
`set-datestyle-order` changes only how PostgreSQL reads ambiguous date input
(`MDY`, `DMY` or `YMD`, with an optional `ISO`). Output stays ISO: a server or
role default with another output style is replaced by ISO while the override is
set, and such a default shown as the prefill is not accepted back unchanged.
`set-parallel-maintenance-workers` (`0..=1024`) affects `CREATE INDEX` and
`VACUUM` run in this session, still capped by `max_parallel_workers` and
`max_worker_processes`. `set-effective-io-concurrency` (`0..=1000`) is a hint.
The [PostgreSQL 17 documentation](https://www.postgresql.org/docs/17/runtime-config-resource.html)
says that where `posix_fadvise` is missing any non-zero value is an error; the
[PostgreSQL 18 page](https://www.postgresql.org/docs/18/runtime-config-resource.html)
does not say so (both checked 2026-12-17). A server error is shown as is. `set-vacuum-cost-delay` (`0..=100`
milliseconds, `ms` or `us` suffix allowed) throttles manual `VACUUM` and
`ANALYZE` in this session only; autovacuum uses `autovacuum_vacuum_cost_delay`.
**Connection details** rows are `Date style`, `Par maint workers`,
`IO concurrency` and `Vacuum delay`. PG 14-18 in hosted CI, 18.7 locally.

**Session settings need autocommit**: every live session-setting control
(`set-search-path`, the three timeouts, TimeZone, `application_name`, `ROLE`,
`work_mem` and the planner and output settings) is refused while a transaction is
open or failed, because PostgreSQL would revert the change on `ROLLBACK` or
`ROLLBACK TO SAVEPOINT` while **Connection details** kept showing the new value.
For a transaction-scoped value, type `SET LOCAL` in the editor. A newly opened
session is in autocommit; the controls are also refused when the transaction
state could not be read. A value changed by SQL you type (`SET`,
`RESET ALL`, `DISCARD ALL`) is not observed: **Connection details** shows the
value last confirmed by a session control.

**Session `search_path`**: `search_path` accepts a comma-separated list of up to
32 schema names (`MAX_SEARCH_PATH_SCHEMAS`, including `$user` / `"$user"` and
quoted identifiers) via `--search-path`, URI or keyword/service `search_path`,
and profile `search-path`. Ignatius validates the schema list without empty
segments or control characters, folds a name without quotes to lower case as
PostgreSQL does, and applies `SET search_path TO ...` using
`quote_identifier` before reading `current_setting('search_path')` into
`SessionInfo::search_path`. Inside the TUI, `set-search-path` updates the active
session's `search_path` (prefilled from a selected schema in Objects or the
current `search_path`) and refuses updates while disconnected, busy, or inside
an open or failed transaction. The live editor confirms the setting with
`SHOW search_path`. Internal
object-tree connections keep their default `search_path`.

**Environment variables read**: `PGHOST`, `PGPORT`, `PGDATABASE`, `PGUSER`,
`PGPASSWORD`, `PGAPPNAME`, `PGSSLMODE`, `PGTARGETSESSIONATTRS`,
`PGCONNECT_TIMEOUT`, `PGSERVICE`, `PGSERVICEFILE`, `PGPASSFILE`, `PGSYSCONFDIR`,
`PGOPTIONS`.

**Files read**: `pg_service.conf`, from `PGSERVICEFILE`, then
`~/.pg_service.conf`, then `$PGSYSCONFDIR/pg_service.conf`. `.pgpass`, from
`PGPASSFILE`, then `~/.pgpass` on Unix or `%APPDATA%\postgresql\pgpass.conf` on
Windows. A space at the end of a `.pgpass` line belongs to the password, and a colon in
the password needs a backslash before it, as in libpq: the password ends at a bare one.
Where a service file has a service or a parameter twice, the first one counts,
as in libpq.

**Applied for TLS**: `sslmode`, `sslrootcert`, `sslcert`, `sslkey`, and their
`PGSSLMODE`, `PGSSLROOTCERT`, `PGSSLCERT`, `PGSSLKEY` equivalents.
`sslcertmode=disable` (`PGSSLCERTMODE`) keeps the client certificate from being
sent. `backup` and `restore` pass it on, and the PostgreSQL client tools know it
from version 16.

### Server options and refused parameters

`options`, or `PGOPTIONS`, can set these with `-c name=value` or `--name=value`:

- `statement_timeout`, `lock_timeout` and `idle_in_transaction_session_timeout`,
  in PostgreSQL's units. A bare number is milliseconds here.
- `search_path`.
- `default_transaction_read_only=on`, which works like `--read-only`.

A flag, a profile field, or a connection parameter of the same name wins. Anything
else in `options` is refused by name with exit `3`, because leaving it out would
change what your SQL does. That includes `endpoint=` and `project=`, which some
hosted providers read to find the database. When the host name already starts with
the endpoint's name, remove `options`: the host name is sent with TLS and is enough.

These parameters stop the connection with exit `3`, because going on without them
would give weaker protection than you asked for, or another server. The message
names the variable when the value came from one:

| Parameter | Variable | Accepted, because it is what happens anyway |
| --- | --- | --- |
| `hostaddr` | `PGHOSTADDR` | |
| `require_auth` | `PGREQUIREAUTH` | |
| `ssl_min_protocol_version` | `PGSSLMINPROTOCOLVERSION` | `TLSv1`, `TLSv1.1`, `TLSv1.2` |
| `ssl_max_protocol_version` | `PGSSLMAXPROTOCOLVERSION` | `TLSv1.3` |
| `sslcertmode` | `PGSSLCERTMODE` | `allow`; `disable` is applied |
| `sslnegotiation` | `PGSSLNEGOTIATION` | `postgres` |
| `sslsni` | `PGSSLSNI` | `1` |
| `gssencmode` | `PGGSSENCMODE` | `disable` |
| `requiressl` | `PGREQUIRESSL` | `0` |
| `channel_binding` | `PGCHANNELBINDING` | |
| `sslcrl`, `sslcrldir` | `PGSSLCRL`, `PGSSLCRLDIR` | |
| `requirepeer` | `PGREQUIREPEER` | |
| `krbsrvname` | `PGKRBSRVNAME` | |
| `sslpassword` | | |

An empty value counts as not given, as in libpq.

**Reported rather than ignored**: any other keyword in a connection string or a
service file that this build does not apply. Every command says so once on standard
error, before it connects: `Note: keepalives: parameter is not applied by this
release`.

A connection string that cannot be read is refused without repeating any of it. In
a URI, write `/` in a password as `%2F`, `?` as `%3F`, `@` as `%40` and `%` as `%25`.

`ignatius config validate` refuses a profile that a command naming it would refuse,
with the same message.

Precedence, highest first: command-line arguments, then a named profile or a
connection string, then the named service, then environment variables, then
built-in defaults. A profile and a connection target may not both be given: both
say where to connect, and choosing between them quietly would be worse than
asking. The password has its own order: the connection string, then `PGPASSWORD`,
then the password file, then the prompt.

**Profiles**: a `[profiles]` table in `config.toml` names a connection, reached
as `@name` or `--profile name`. A profile carries `host`, `port`, `dbname`,
`user`, `sslmode`, `target-session-attrs`, `environment`, `read-only`,
`description`, `auth`, `statement-timeout`, `lock-timeout`,
`idle-in-transaction-session-timeout`, and `search-path`, and nothing else. It
never carries a password.

## First-run preferences and offline fonts

The Studio Preference Tuner opens in a full-screen session when Ignatius is
using built-in defaults because `config.toml` is missing and no crash recovery
is pending. `--no-setup` or `IGNATIUS_NO_SETUP=1` bypasses automatic setup
without writing a configuration file. Run `ignatius setup` to open it without
a database target, or choose **Tune preferences** in the command palette.

The tuner previews icons, theme, density, mouse support and motion. The review
shows the destination and the complete `[ui]` patch. Save reports whether
the settings were written. `Esc` chooses built-in defaults on first run and
shows whether that write succeeded. On later visits, `Esc` cancels the preview.

The install option under **Icons & Symbols** and `ignatius setup --install-font`
use the bundled Nerd Fonts Symbols Only 3.5.1 font offline. Installation targets
the current user's font directory, reuses a byte-identical file, and preserves
an occupied destination when its bytes differ. Choose the `nerd-font` glyph tier
explicitly in the tuner or in `[ui]`.
[Font locations and license](../../assets/fonts/README.md) and
[object icons by kind](../design/icons-and-motion.md#object-symbolism).

## Interactive connection picker

When profiles exist and the interactive client was started without a target,
profile flag, route option, or safety option, the first frame opens a searchable
picker. Its first row is then `Use default connection settings`; it uses the ordinary
CLI, service-file, environment and built-in precedence. The remaining rows are
the profiles in deterministic configuration order. Their detail is a bounded,
display-only summary of known fields: location, database, role, TLS mode,
environment, session timeouts when configured, read-only posture, provider
name, description and configuration validation. Unknown profile fields are not
copied into the model or rendered.

`--environment` and `--read-only` from the command line keep applying when the picker leads
back to the same server and database by the same choice: the profile that the client was
started with, or the default row when it was started without one. Another profile uses its
own classification and read-only setting, also when it leads to the same database. `localhost` and
`127.0.0.1` count as two servers, so look at the header after a choice. Other
flags, such as `--sslmode` or `--statement-timeout`, do not apply to these rows.

A client that was started with a target, a profile or plain defaults offers **Connect again as
started** as the first row, also without any profile. It resolves the same address with every
flag of the command line again, as a new start would. The client keeps the address in memory
only, and shows it without a password. It does not keep a password that you typed: it asks
again, unless the address, the environment or a password file holds one. When a service file
now leads to another server or database, it refuses.

Reading or searching the picker performs no network call, provider command,
metadata load, history write or configuration change. Enter sends only the
selected profile name to the runtime, which reuses the existing profile resolver,
target resolver and cloud-auth boundary. A profile with an invalid or secret-
shaped field therefore fails through the existing diagnostic rather than being
silently treated as the default route. Explicit targets and options retain the
existing pre-terminal resolution path, so this is an interactive convenience,
not a new connection precedence rule.

`Ctrl+K n` opens the picker again after a connection is quiet. A running query,
plan or connection attempt keeps the picker unavailable. After a selection the
old server facts, retained result, object tree, completion catalogue, pending
prompts and trust surface are cleared; the editor, type-label preference and
frozen-first-column preference remain. Late work from the previous target is
discarded by a runtime connection generation. Plain and scripted commands do
not open or inherit this surface.

## Differences from `psql`

This is not a `psql` replacement and does not claim meta-command compatibility.
Deliberate differences:

- **Command tags.** The driver exposes a row count rather than the full tag text,
  so a completed statement reads "3 rows affected" rather than "INSERT 0 3".
  One tag is acted on. PostgreSQL answers `COMMIT`, `END` or `PREPARE TRANSACTION`
  in a failed transaction with `ROLLBACK` and no error, where `psql` prints that
  tag. Ignatius reports an error, `the transaction was rolled back, not committed`,
  with exit `7`. The statements after it do not run, and the history keeps
  `rolled back` as the outcome.
- **Statement boundaries** used for sending assume
  `standard_conforming_strings = on`, the default since PostgreSQL 9.1.
  Backslash escapes are honoured only inside `E'...'`,
  where the `E` is a token of its own (`name'...'` and `LIKE'...'` are not
  escape strings), including the segments continued onto later lines. A `--`
  comment ends at a carriage return or a line feed.
  The client does not track the setting. Instead, SQL holding a backslash is
  also read as the server would with it off, when that reading lexes to the end:
  the write guard, production reviews and refusals, plain mode, runbooks,
  benchmarks, `\watch` and result refresh act on the more dangerous reading and
  say when only that reading raised it. Plan, plan diff and benchmark refuse
  SQL that reads as more than one statement, and the editor's query wraps and
  source-column mapping refuse SQL that reads differently. A Data Browser page
  whose filter and cursor values would read differently is not requested.
  Literals the client builds (page cursors, drafts, exports, reviewed DDL,
  catalog queries and `COPY` options) are written as `E'...'` when they hold a
  backslash, so they read the same under either setting.
  Known limitations with the setting off: sending still splits on the reading
  with it on, so one piece can hold several server statements, which the review
  has covered but the result view does not show separately; highlighting,
  formatting, outline, caret mapping and statement-at-cursor still assume it on;
  and SQL you type keeps its own meaning, including what a backslash does. A
  string holding SQL after a backslash-quote, such as
  `'C:\dir\', 'x; DROP TABLE t; --'`, is over-reported on every server.
  Classification remains advisory: database permissions are the boundary.
  Dollar tags follow PostgreSQL's identifier byte rules with exact case
  matching. A dollar sign inside an unquoted identifier remains part of
  that identifier.
  [PostgreSQL 18 lexical rules](https://www.postgresql.org/docs/18/sql-syntax-lexical.html#SQL-SYNTAX-DOLLAR-QUOTING)
- **NULL rendering.** `psql` shows an empty cell by default. This shows `[null]`,
  because a NULL must be distinguishable from an empty string and from the text
  `NULL`. `ignatius query` writes NULL as an empty field in CSV and TSV, matching
  `psql`. `ignatius import` and `export` use the defaults of `COPY`: an empty
  field in CSV and `\N` in TSV, and `--null` changes them. `ignatius run-routine` shows `[null]` in its table and
  `null` in its JSON. The routine runner screen quotes each returned value and
  leaves `NULL` without quotes.
- **On error, execution stops.** Statements after a failure do not run, and the
  results produced before it are still returned.
- **Backend loss.** A PostgreSQL FATAL or PANIC response during query execution
  reports connection loss and an unknown statement outcome. A delivered
  SQLSTATE is retained. Check database state before manually rerunning a write
  after connection loss or a local result-retention refusal.
- **Bounded meta-commands (Feature 050).** Built-in interactive and plain-mode
  meta-commands (`\d`, `\dt`, `\di`, `\dv`, `\dn`, `\df`, `\du`, `\l`,
  `\conninfo`, `\timing`, `\x`, `\watch`, `\format`, `\?`) cover daily
  inspection and watch loops; full `psql` scripting parity (`\if`, `\gset`,
  arbitrary shell `\!`) remains intentionally out of scope.
  Switching connections stops a running watch. After a switch, bare `\watch`
  needs a completed query from the current connection. Server positions for
  bare watch and periodic iterations identify the watched query and preserve
  the editor caret and focus. The first execution of literal companion SQL
  can point into its original editor draft. Scheduled runs wait while a
  named-parameter prompt or run confirmation is open.
  Run Statement on a trailing directive watches only the preceding statement.
  Run Buffer uses the full SQL prefix. On SQL, Run Statement executes the
  selected statement once. The full directive is validated before scheduling.
  Starting either form of watch requires SQL without named parameters.
  Starting a watch on PROD also requires every statement to be classified
  as a read by the same advisory rule used for production confirmation.
  Ordinary Run prompts for named values or required production confirmation
  for one execution.
- **Guided full-screen editing (Feature 076).** Choose **Prepare psql command**
  in the command palette to put a supported directive into an empty scratch tab
  or a new tab for review and explicit execution. **Append to editor SQL** adds
  `\watch` to a compatible read statement. **Remove psql command** previews a
  standalone command or trailing watch directive. The wrapped review exposes
  removal at the end. It removes the exact directive in one undoable editor
  change and retains the caret's position within the remaining SQL.
  [Guided command walkthrough](../product/journeys.md#when-a-psql-command-needs-preparing-or-removing)

## SQL buffer formatting

The full-screen editor exposes local formatting through `Ctrl+K q`, the command
palette, and `Ctrl+Shift+F` where the terminal sends it. GNOME Terminal, Xfce
Terminal and Konsole keep that key for their own search, and a terminal without the
Kitty keyboard protocol sends it as `Ctrl+F`, which opens Find. `Ctrl+Shift+D` for
Duplicate line also needs that protocol; without it use the command palette or bind
`duplicate-line` to another key. Plain mode exposes the same operation as
`\format` before the pending statement is terminated. The formatter is
PostgreSQL-aware but intentionally lexical and conservative: major clauses,
boolean predicates, joins and eligible top-level lists receive deterministic,
idempotent layout, while keyword case, string literals, quoted identifiers,
dollar-quoted bodies, comments and SQL values retain their exact source bytes.

A changed buffer is one undoable edit (one Undo restores the complete prior
buffer) and the cursor is mapped to a UTF-8-safe logical position that follows
its token when layout changes. Empty, comment-only, already formatted,
malformed and over-limit input receives a value-free outcome and is left
untouched. An unterminated protected region or an over-limit buffer is refused
with its kind, location or size, and a next action; raw SQL is not included in
the message. The source bound is 1 MiB of UTF-8 bytes. Formatting does not
execute SQL, contact PostgreSQL, load metadata, write history or files, read the
clipboard, alter JSON, NDJSON, CSV, TSV, Markdown, table, or streaming export
output, or emit telemetry. In plain mode, a successful `\format` preview is
written to stderr while stdout remains reserved for result data; the pending
buffer is replaced only after formatting succeeds.

## SQL editor power tools

The SQL editor supports purely in-memory, UTF-8-safe line operations and bounded
literal search/replace with zero disk I/O and zero database calls:

- **Line operations and jump to line**: `toggle-comment` (`Ctrl+/`) toggles
  leading `-- ` comments while preserving indentation; `duplicate-line`
  (`Ctrl+Shift+D`) duplicates the active line below; `move-line-up` (`Alt+Up`)
  and `move-line-down` (`Alt+Down`) swap adjacent lines without adding undo
  history on boundary no-ops; `delete-line` removes the active line as one undo
  step while preserving LF/CRLF separators and clamping the UTF-8 caret column;
  `jump-to-line` (`Ctrl+L`) moves the caret to a 1-based line without mutating
  SQL text, `modified`, revision, or undo history; and `next-statement` /
  `prev-statement` jump across statement boundaries using the `query::statements`
  lexer (honoring quoted strings and dollar quotes) without mutating buffer state.
  Each mutating operation records one undoable edit.
- **Bounded literal Find & Replace**: `find-in-buffer` (`Ctrl+F`),
  `replace-in-buffer` (`Ctrl+H`), `find-next` (`F3`), and `find-prev`
  (`Shift+F3`) perform non-overlapping UTF-8-safe literal search capped at
  `MAX_FIND_MATCHES = 10_000` (avoiding regex backtracking). Inside the bar,
  `Alt+C` toggles case sensitivity, `Alt+R` replaces the active match, `Alt+A`
  runs an atomic single-undo Replace All, and `Esc` or switching editor buffers
  clears ephemeral Find/Replace state cleanly.
- **Offline SQL statement outline and quick jump**: `statement-outline` parses
  the active editor buffer locally (bounded to `MAX_OUTLINE_BYTES = 1_048_576`,
  `MAX_OUTLINE_STATEMENTS = 500`, `MAX_OUTLINE_PREVIEW_LINES = 24`, and
  `MAX_OUTLINE_PREVIEW_BYTES = 2048`), honors `-- @name:` comment labels, shows
  advisory keyword impact tags, pre-selects the statement containing the caret,
  and jumps the editor cursor without modifying SQL text, undo history, disk
  state, or database sessions.
- **Statement-level editor transforms**: `format-statement`,
  `toggle-statement-comment`, `wrap-statement-in-cte` (`SELECT`/`VALUES`
  into `WITH base AS (...) SELECT * FROM base`), `wrap-statement-in-count`
  (`SELECT`/`VALUES`/`WITH` into `SELECT count(*) AS row_count FROM (...) AS
  sub`), `wrap-statement-in-subquery` (`SELECT`/`VALUES`/`WITH`/`TABLE` into
  `SELECT * FROM (...) AS sub`), `wrap-statement-in-temp-table`
  `CREATE TEMP TABLE tmp_result AS`), `wrap-statement-in-json-agg`
  (`SELECT COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb) AS rows_json FROM (...)
  AS sub`), `wrap-statement-in-do-block` (wrapping eligible statements in a
  collision-safe `DO $$ ... $$;` block while refusing transaction-control and
  `VACUUM`/`CLUSTER`/`REINDEX`), `wrap-statement-in-exists` (wrapping
  `SELECT`/`VALUES`/`WITH`/`TABLE` queries in `SELECT EXISTS (...) AS has_rows`),
  `wrap-statement-in-temp-view` (wrapping queries in
  `CREATE OR REPLACE TEMP VIEW tmp_view AS ...`),
  `wrap-statement-in-materialized-cte` (wrapping queries in
  `WITH base AS MATERIALIZED (...) SELECT * FROM base`),
  `toggle-statement-for-update` (toggling trailing `FOR UPDATE SKIP LOCKED` on
  `SELECT`/`TABLE`/`WITH SELECT` queries while stripping `FOR UPDATE`/`NOWAIT`
  and refusing `FOR SHARE` or `OF ...` clauses),
  `wrap-statement-in-not-materialized-cte` (wrapping queries in
  `WITH base AS NOT MATERIALIZED (...) SELECT * FROM base`),
  `wrap-statement-in-row-number` (wrapping queries with
  `SELECT row_number() OVER () AS row_num, sub.* FROM (...) AS sub`),
  `wrap-statement-in-prepare` (wrapping `SELECT`/`VALUES`/`WITH`/`TABLE`/`INSERT`/`UPDATE`/`DELETE`/`MERGE`
  statements in `PREPARE ignatius_stmt AS ...`),
  `toggle-statement-on-conflict-do-nothing` (toggling untargeted
  `ON CONFLICT DO NOTHING` on `INSERT` statements before any `RETURNING` clause
  while refusing targeted or `DO UPDATE` conflict clauses),
  `wrap-statement-in-not-exists` (wrapping queries in
  `SELECT NOT EXISTS (...) AS is_empty`), `wrap-statement-in-json-pretty`
  (wrapping queries in
  `SELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)) AS rows_json FROM (...) AS sub`),
  `wrap-statement-in-explain-json` (wrapping explainable non-`EXPLAIN`
  statements in `EXPLAIN (FORMAT JSON)`), `toggle-statement-fetch-first`
  (toggling trailing `FETCH FIRST 100 ROWS ONLY` on queries and stripping
  simple `FETCH FIRST|NEXT [<n>] ROW|ROWS ONLY` clauses while refusing
  `LIMIT`, `OFFSET`, `FOR UPDATE/SHARE`, or `WITH TIES`),
  `wrap-statement-in-explain-analyze-buffers` (wrapping explainable
  non-`EXPLAIN` statements in `EXPLAIN (ANALYZE, BUFFERS)`),
  `wrap-statement-in-row-json` (wrapping queries in
  `SELECT to_jsonb(sub.*) AS row_json FROM (...) AS sub`),
  `wrap-statement-in-distinct-count` (wrapping queries in
  `SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows FROM (...) AS sub`),
  `wrap-statement-in-explain-analyze-json` (wrapping eligible statements in
  `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)`), `wrap-statement-in-result-checksum`
  (wrapping read queries in deterministic `row_count` and `result_md5`
  checksumming), `wrap-statement-in-declare-cursor` (wrapping read queries in a
  transactional `BEGIN; DECLARE ignatius_cur CURSOR FOR ...; FETCH ALL; CLOSE;
  ROLLBACK;` script), `toggle-statement-for-share` (toggling trailing `FOR SHARE`
  on eligible `SELECT` statements without conflicting row locks or `FETCH`),
  `wrap-statement-in-explain-verbose-settings` (wrapping eligible statements in
  `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)`), `wrap-statement-in-duplicate-rows`
  (wrapping read queries in `SELECT to_jsonb(sub.*) AS row_json, count(*) AS duplicate_count ... HAVING count(*) > 1`),
  `wrap-statement-in-temp-table-drop` (wrapping read queries in
  `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS`),
  `toggle-statement-for-no-key-update` (toggling trailing `FOR NO KEY UPDATE`
  on eligible `SELECT`, `TABLE`, or read-only `WITH` queries while refusing
  conflicting or table-targeted row locks),
  `wrap-statement-in-explain-analyze-verbose` (wrapping eligible statements in
  `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)`),
  `wrap-statement-in-sample-rows` (wrapping read queries in
  `SELECT * FROM (...) AS sub ORDER BY random() LIMIT 20`),
  `wrap-statement-in-distinct-rows` (wrapping read queries in
  `SELECT DISTINCT * FROM (...) AS sub`),
  `toggle-statement-for-key-share` (toggling trailing `FOR KEY SHARE` on
  eligible `SELECT`, `TABLE`, or read-only `WITH` queries while refusing
  conflicting or table-targeted row locks),
  `wrap-statement-in-explain-costs-off` (wrapping eligible statements in
  `EXPLAIN (COSTS OFF)`),
  `wrap-statement-in-explain-wal` (wrapping eligible statements in
  `EXPLAIN (ANALYZE, BUFFERS, WAL)`),
  `wrap-statement-in-first-row` (wrapping read queries in
  `SELECT * FROM (...) AS sub LIMIT 1`),
  `toggle-statement-union-all` (toggling top-level `UNION` and `UNION ALL` on
  eligible set queries while refusing `UNION DISTINCT` or mixed operators),
  `wrap-statement-in-explain-yaml` (wrapping eligible statements in
  `EXPLAIN (FORMAT YAML)`), `wrap-statement-in-explain-no-timing` (wrapping
  eligible statements in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`),
  `wrap-statement-in-explain-xml` (wrapping eligible statements in
  `EXPLAIN (FORMAT XML)`), `toggle-statement-nowait` (toggling `NOWAIT` on a
  trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY
  SHARE` row lock while refusing `SKIP LOCKED` or table-targeted lock clauses),
  `wrap-statement-in-explain-summary` (wrapping eligible statements in
  `EXPLAIN (SUMMARY ON)`), `wrap-statement-in-explain-settings` (wrapping
  eligible statements in `EXPLAIN (SETTINGS ON)`),
  `wrap-statement-in-explain-verbose` (wrapping eligible statements in
  `EXPLAIN (VERBOSE)`), `toggle-statement-skip-locked` (toggling `SKIP LOCKED`
  on a trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR
  KEY SHARE` row lock while refusing `NOWAIT` or table-targeted lock clauses),
  `wrap-statement-in-explain-buffers` (wrapping eligible statements in
  `EXPLAIN (BUFFERS)`), `wrap-statement-in-column-nulls` (wrapping eligible
  read queries in a `json_each(to_json(sub.*))` per-column profile in column
  order, where `null_or_json_null_count` counts SQL `NULL` and JSON `null`
  alike and `other_value_count` counts the rest, refusing a data-modifying `WITH`; a query that returns no rows yields
  no profile rows, not one row per column with a zero count),
  `toggle-statement-intersect-all` (toggling top-level `INTERSECT` and
  `INTERSECT ALL` on eligible set queries while refusing `INTERSECT DISTINCT` or
  mixed operators), `toggle-statement-except-all` (toggling top-level `EXCEPT`
  and `EXCEPT ALL` on eligible set queries while refusing `EXCEPT DISTINCT` or
  mixed operators),
  `toggle-statement-concurrently`, `toggle-statement-not-valid`,
  `toggle-statement-if-exists`, and `toggle-statement-if-not-exists` (DDL text
  edits that run nothing and refuse other statement shapes; they do not know the
  transaction state (concurrent `CREATE INDEX`, `DROP INDEX` and `REINDEX` fail
  inside a transaction block), partitioning, or whether a materialized view has
  the unique index a concurrent refresh needs; `NOT VALID` leaves existing rows
  unchecked and `IF NOT EXISTS` does not compare an existing definition),
  `toggle-statement-offset` (toggling trailing `OFFSET 100` after compatible
  `LIMIT` clauses and stripping simple `OFFSET <n> [ROW|ROWS]` while refusing
  `FETCH`, `FOR UPDATE/SHARE`, or non-trailing `OFFSET`),
  `toggle-statement-limit` (appending or
  removing a trailing simple `LIMIT 100` while refusing `OFFSET`, `FETCH`, or
  `FOR UPDATE`/`SHARE`), `toggle-statement-explain` (adding
  `EXPLAIN (ANALYZE, BUFFERS)` or stripping modern `EXPLAIN (...)` and legacy
  `EXPLAIN ANALYZE/VERBOSE` prefixes on explainable statements),
  `toggle-statement-distinct` (toggling top-level `DISTINCT` on `SELECT` while
  replacing `ALL` and refusing `DISTINCT ON (...)`),
  `toggle-statement-returning` (appending or stripping trailing `RETURNING *` on
  `INSERT`/`UPDATE`/`DELETE`/`MERGE` while refusing custom `RETURNING` clauses),
  `wrap-statement-in-transaction` (`BEGIN; ... ROLLBACK;` while refusing
  transaction-control, `VACUUM`/`CLUSTER`/`REINDEX`, `CREATE`/`DROP DATABASE`,
  `ALTER SYSTEM`, and `CONCURRENTLY` statements), `strip-statement-comments`
  (removing `--` and nested `/* ... */` comments while preserving strings,
  quoted identifiers, dollar quotes, and token separation),
  `minify-statement` (collapsing whitespace onto one line while refusing `--`
  line comments and multi-line tokens), lexer-aware `uppercase-statement-keywords` /
  `lowercase-statement-keywords` (skipping strings, comments, quoted
  identifiers, `.` members, and `::` casts), `duplicate-statement`, and
  `delete-statement` (removing only the active statement and redundant blank
  separator lines) transform only the active statement under the cursor within
  `MAX_STATEMENT_OP_BYTES`
  (`1 MiB`) as single undoable edits while preserving neighboring SQL and
  LF/CRLF line endings. `copy-statement-sql` routes the active statement strictly
  through the opt-in `[clipboard] osc52 = true` value-free confirmation review.
  Wraps that read a query (count, subquery, temporary table and view, CTE,
  cursor and the rest of that family) refuse a data-modifying `WITH`;
  `PREPARE` and `EXPLAIN` wraps accept it. The row-lock, `NOWAIT`,
  `SKIP LOCKED` and `UNION`, `INTERSECT` and `EXCEPT` `ALL` toggles refuse it
  too.

## Prompted named parameters

The full-screen and plain interactive clients support bounded named placeholders
such as `:customer_id`. A placeholder is recognised only in executable SQL,
outside strings, quoted identifiers, dollar-quoted bodies and comments; casts
such as `value::text` and existing `$1` text remain unchanged. Up to 64 distinct
names are accepted, in first-use order, and repeated occurrences share one
answer.

In an array slice a name right after a number, `)` or `]`, as in `a[1:n]`, is a
column and not a placeholder. After a word the two look alike: write `a[low : high]`
with a space after the colon for columns.

The full-screen prompt and plain mode ask for hidden values after any required
production confirmation. Empty text is valid, values are treated as literal
text data, and NUL is refused before the statement is sent. Values are escaped
at the existing simple-query boundary without type inference. Non-interactive
`query` never prompts: it requires one `--param-env NAME=VARIABLE` mapping per
name, reads UTF-8 values from the environment, and validates the complete set
before resolving a target. The template, not the answers, is retained in
history and editor state. A server position after expansion is shown as
technical information without a guessed template caret.

Runtime binding requires a fresh `SHOW standard_conforming_strings` response
of exactly `on`. With `off` or an unavailable response, the request refuses
before the requested SQL is sent; restore the setting separately. Buffered
execution rechecks before each separately sent statement and keeps an already
completed prefix once. Streaming checks before its unchanged whole Query
message, preserving PostgreSQL's initial parsing and implicit transaction.
User-SQL methods on one session serialize that check/bind/send interval;
metadata reads and cancellation remain independent. The read-only setting
probe adds a database round trip per separately sent parameterized statement,
and parameterized elapsed time includes it. No setting, transaction or statement
is changed or retried automatically.

For parameterized execution/export errors, server-controlled message, detail,
hint, context and object fields are omitted because they can contain original,
transformed or truncated values. The omission is explicit; classification,
validated SQLSTATE, statement ordinal and numeric server position remain
available with built-in recovery guidance. Ordinary query diagnostics keep
their existing detail. From the first parameterized send until disconnect,
server notices use fixed privacy wording and validated SQLSTATE only, including
delayed notices from completed or interrupted work. Deliberately returned query
and export rows remain output.

Saved queries are regular `.sql` files. Loading or saving a linked/non-regular
entry refuses; the list skips it. Saved-query writes stage new bytes in private
sibling temporary files and sync them before publication. Earlier interrupted
temporary files are preserved for inspection.

## Saved query collections and offline CLI

Saved queries live in `queries_dir` as plain PostgreSQL `.sql` files either at
the root (`monthly-revenue`) or inside a single-level collection subdirectory
(`billing/monthly-revenue`). Optional leading SQL header comments
(`-- @tag:`, `-- @tags:`, and `-- @description:`) supply normalized tags and a
description while keeping every file valid PostgreSQL SQL for `psql` or any
editor.

Name and path validation is a security boundary: at most one `/` is permitted
with non-empty segments before and after `/`; `\`, `:`, `.`, `..`, control
characters, and Windows-reserved device names (`CON`, `PRN`, `AUX`, `NUL`,
`COM1`-`COM9`, `LPT1`-`LPT9`) are rejected across both collection and query-stem
segments; `symlink_metadata` refuses symlinked collection directories or
non-regular leaf files; directory scans skip nested depths beyond level 1; and
reads and saved bytes, including the final newline, are bounded at 1 MiB
(`MAX_QUERY_FILE_BYTES`). A listed name includes the filename extension when
that is required for the name to resolve to the original file.

In the TUI (`Ctrl+K o`), Saved Queries searches across query name, collection,
`#tag`, description, and SQL text, and displays a bounded multi-line SQL preview
(up to 24 lines / 2048 bytes). Offline CLI parity is available through
`ignatius queries list [--collection <NAME>] [--tag <TAG>] [--format text|json]`
and `ignatius queries show <NAME>`, respecting `--config-dir` with zero
database or network calls. In the full-screen client, opening a saved query
preserves an existing draft by using a new tab when needed. Opening uses the
same file version that supplied the preview. Reopen the list if the file changed.

**Save query** can create an unused name and update a tab's unchanged file
version. For an occupied or changed name, the workbench shows the complete
relative filename and defaults to **Edit name**. Choose **Replace file** to
confirm against that version. A filename hidden by redaction offers **Edit
name** and **Close**. If publication conflicts with another writer, a
same-directory `.previous` file can retain the prior bytes. The original name
can be briefly vacant during replacement and may stay vacant after interruption.
On Windows, a read-only destination refuses replacement.

**Remove saved query** shows the exact relative filename, including its
collection, and defaults to **Keep**. When the complete filename fits, confirm
to move the reviewed file to its `.removed` sibling. Confirmation checks the
bytes that supplied the preview, including bytes beyond the visible portion.
If the file changed or cannot be verified, reopen the library to review it
again. An existing recovery sibling is preserved. Rename the moved file to
its original name to recover it. User snippets follow the same confirmation
and recovery rules in the snippet library (`Ctrl+K ;`). `ignatius snippet add`
refuses a name that you already use, with exit `2`, unless `--force` is given.
[Keymap](../design/keymap.md#chords)

## Adaptive chord guide and buffer tabs

Pressing `Ctrl+K` renders `CHORDS` in 1, 2, or 3
balanced columns selected dynamically from chord count, terminal width, and
terminal height (`area.width >= 114` uses 3 columns when 2 columns exceed
available inner height), truncating only overlong descriptions with ellipses
and preserving layout parity in both Unicode and ASCII modes.
`Ctrl+Q` keeps its default quit action while the chord guide is open.
Below 40 columns or 8 rows, the warning reports the usable minimum and a pending
chord is cleared. The configured quit key remains active while the warning shows.

In the editor, press and release `Ctrl+K`, then press `Space` for completion.
`Ctrl+Space` also works when the terminal forwards it. The palette's **Show
schema completion** offers local suggestions while disconnected. The active
prefix is set by `keys.begin-prefix`, and custom direct bindings from
`keys.complete` take precedence in shortcut hints.
Completion replaces the whole word at the caret. When a database suggestion
supplies the schema, the inserted SQL quotes both the schema and object name.
An existing schema qualifier stays in place. In plain mode, `\use` accepts
a list number or an unambiguous name. If several matches share the name,
choose a number from the list.
Column completion follows the exact schema and table written in SQL. Quoted
names preserve case and bare names fold to lowercase. Bare relation names use
the query backend's observed effective schema order, including implicit
system and temporary schemas. Qualify the name to see its columns while
binding is unresolved. A CTE keeps its own identity when a table has the same
name.
In a joined SELECT, duplicate columns show and insert the selected source
qualifier. A `USING` list offers unused shared names. A `USING` or
`NATURAL JOIN` offers the merged column when its bare name is unique.
On a shared workbench connection, catalogue reads require an idle backend.
If a reload is deferred, the workbench keeps any previous tree and completion
snapshot available. End the transaction or let the active query finish, then
choose **Reload the object tree**. A dedicated metadata connection can refresh during
a user transaction. In plain mode, a cold `\complete` offers keywords while
a transaction is open and can load the schema on the next `\complete` after
the session returns to idle.

Up to 16 SQL editor buffers support session pinning (`Ctrl+K 9` / `pin-buffer`),
session renaming (`Ctrl+K 0` / `rename-buffer`), searchable tab switching
(`switch-buffer`), scratch duplication (`duplicate-buffer`, clearing saved-file
associations), and pinned-safe cleanup (`close-other-buffers`, keeping the
active tab, pinned tabs, and split-mode invariants intact). Pinned tabs display an
explicit marker (`◆ ` in Unicode or `[P] ` in ASCII) and refuse `close-buffer`
(`Ctrl+K -`) with `"Buffer is pinned; unpin it before closing."` until unpinned.
Buffer renaming uses a single-line prompt that sanitizes control and bidi
characters, trims whitespace, caps titles at 48 characters, refuses empty names,
and writes nothing to disk.

## Pinned result snapshot diffing

The TUI exposes `pin-result` and `compare-result` (in the command palette and
Results footer/bindings) to pin an ephemeral in-memory baseline (`PinnedResult`)
from a retained result set and diff it against a later retained result in a
scrollable `ResultDiff` overlay. Snapshots are bounded at 10,000 rows, 512
columns, and 64 KiB per cell, never touch disk or crash-recovery journals, and
clear automatically on connection target switches, profile switches, or quit.
The result compared with it gets the same bounds. A longer cell is shown by its
start, its length and a digest of all of it, so a change further on still counts.

Row matching prefers a unique non-NULL shared key column (`Keyed`) and falls
back explicitly to `Positional { reason }` alignment when no unique non-NULL key
is available, reporting `SchemaDelta`, `[+]`/`[-]`/`[~]`/`[=]` badges, and
truncation flags truthfully. Offline CLI parity via
`ignatius result-diff <BASELINE> <CURRENT> [--key <COLUMN>] [--format text|json|markdown] [--output <PATH>] [--force]`
parses local JSON or NDJSON exports up to 16 MiB (JSON nesting depth 64),
rejects symlinks and non-regular inputs, writes `--output` atomically, and
never opens a database or network connection.

## Reviewable cell-to-UPDATE

The interactive client supports a deliberately narrow result-cell write flow.
With Results focused, `Ctrl+K u` or the command palette accepts only a direct
single-table `SELECT` with direct projections, optional aliases or `*`. The
query backend resolves the relation in its effective PostgreSQL search path,
including its temporary schema. An explicit `pg_temp` qualifier resolves to
that backend's physical temporary schema. PostgreSQL metadata supplies the
relation kind, read and update privileges, columns and primary-key membership.
Only ordinary and partitioned tables with all primary-key columns
projected and non-NULL in the selected row are eligible; a primary-key cell is
not an editable target. A table with inheritance children is refused, because a
child can hold the same key; a partitioned table is not.

Joins, subqueries, CTEs, expressions, set operations, views, missing keys,
read-only sessions and production-classified connections are refused. The
query backend checks its effective transaction read-only setting before
replacement input, including explicit read-only transactions and changes
to the session default. A refusal preserves the caller's transaction. A
`FROM ONLY` source is also refused because the generated statement would not
carry `ONLY` and could reach inherited rows. The
replacement prompt accepts literal text, including empty text, and has a
separate review step. The review shows the exact bound `UPDATE` and says that
nothing has been sent. Enter emits one `ExecuteParameterized` effect; Esc emits
none. The template can be recorded in history, but replacement and key values
remain secret-bound until execution. The prior result is a snapshot and is not
rerun automatically. The generated statement is bounded at 16 KiB after
binding.

The review is not a lock. It does not lock the row during review, and instead
guards ordinary and structured cell edits optimistically: the generated `UPDATE`
matches the primary key AND verifies that the observed cell value is still
unchanged (`IS NULL`, or `IS NOT NULL` and bytewise equal via
`pg_catalog.format('%s', column) COLLATE pg_catalog."C" OPERATOR(pg_catalog.=)`
against a secret-bound `:__ignatius_old_value` parameter kept out of
`sql_template`, `Debug`, history, and diagnostics). A concurrent change to the
observed cell or a concurrent deletion reports zero rows affected
(`UPDATE matched 0 rows: the row was deleted or the observed cell value changed concurrently. Nothing was retried; refresh (F6) to read current data.`).
Ignatius does not retry the update or silently roll back; the row count the
server returns is the truthful outcome, and the operator can refresh (`F6`) to
inspect current data.

## Explicit retained-result refresh

The interactive client exposes `F6`, an enhanced-terminal `Ctrl+Shift+R` alias,
the command palette and the contextual Results footer for one deliberate
refresh of a completed result. Traditional terminals can encode
`Ctrl+Shift+R` as `Ctrl+R`, so `F6` is the portable direct key.
Refresh is available only with Results focused, a usable idle connection, a
non-failed transaction, and a retained result whose source is exactly one
read-classified statement. The retained source is used instead of the current
editor buffer, so editing SQL after a result does not change what this action
would send. Multi-statement, write, structural, destructive and unrecognised
sources are refused. Classification is advisory and does not replace
PostgreSQL permissions or a server read-only setting.

Named parameters are prompted again with the existing masked prompt, and prior
values are never reused. The request follows the ordinary execution, result,
history, cancellation and diagnostic boundaries, produces at most one
execution effect, and replaces the result only after the server responds. A
zero-row result remains eligible when its result set and source are retained.
Focus changes, filtering, sorting, layout controls, reconnect, cell-update
completion and an earlier refresh outcome never start a request. Failures and
connection loss are stated as actual or unknown outcomes without retry.
If PostgreSQL reports an error position, the diagnostic identifies the
retained query as its source and leaves the editor caret and focus in place.

## Transaction state

After execution, the client sends an empty Query and reads the query backend's
transaction status from the corresponding `ReadyForQuery` response. The status
distinguishes autocommit, an open transaction and a failed transaction. An
unavailable response is shown as unknown.

The exchange takes one round trip and leaves transaction setup available after
`BEGIN`. For example, `SET TRANSACTION ISOLATION LEVEL SERIALIZABLE` can run in
a separate submission before the first query that takes a snapshot.
[PostgreSQL protocol reference](https://www.postgresql.org/docs/18/protocol-message-formats.html)

From the Command Palette (or `[keys]`), `begin-transaction`, `commit-transaction`,
`rollback-transaction`, `create-savepoint`, `rollback-to-savepoint`, and
`release-savepoint` execute explicit `BEGIN`, `COMMIT`, `ROLLBACK`,
`SAVEPOINT "..."`, `ROLLBACK TO SAVEPOINT "..."`, and `RELEASE SAVEPOINT "..."`
controls serialized on the user query gate without altering the SQL editor
buffer, history, or retained results. Savepoint names are validated up to 63
UTF-8 bytes (`NAMEDATALEN - 1`) without NUL or control characters, and the
session-scoped stack is capped at 64 entries (`MAX_SAVEPOINTS = 64`) and cleared
on `COMMIT`, `ROLLBACK`, autocommit observation, disconnect, or profile switch.
On `PROD`-classified targets, `commit-transaction` pauses for explicit review
before sending `COMMIT`, while `rollback-transaction` and `rollback-to-savepoint`
remain directly available to recover failed transactions. No automatic rollback
or retry is performed.

## Connection poolers

A direct connection, or a pool in session mode, is the safest choice. Settings work
there as described in this document. Only the client's object tree and `fleet` go
without their own limits behind any pooler.

A proxy that pools by transaction, such as PgBouncer with
`pool_mode = transaction`, gives a server session to another client after each
transaction. A setting that one client makes for its session then reaches the
next: read-only makes its writes fail with SQLSTATE `25006`, and a time limit
cancels its statements. So behind such a proxy Ignatius leaves the server session
as it found it:

- **One data statement in `query` or `export`** gets `--read-only`, the time limits
  and the search path inside a transaction of its own, which stays on one server
  session. A proxy that pools by statement allows no transactions, so with such a
  setting the statement fails before it is sent.
- **The client, scripts and every other command** need a setting to last. When
  `--read-only`, a time limit or a search path was asked for, by an option, the
  connection string, a profile or `[connection]`, and the proxy cannot keep it,
  Ignatius stops with exit `4` before anything runs.
- **Commands that only read the catalogue**, such as `activity`, `audit`,
  `replication` and `migrate status`, go on without `--read-only`, because they
  never write. So does `plan-history capture`, which has a read-only transaction of
  its own. A time limit or a search path that was asked for stops them as well.
- **`[query] statement-timeout-ms`** and the limits that Ignatius sets by itself are
  no reason to stop. They are not set, and the client, `query` and
  `connect --check` say so when the first is not in force.
- **A setting changed in the running client**, such as `toggle-read-only`,
  `set-statement-timeout`, `set-session-role`, `set-work-mem` or a planner setting,
  is refused before anything is sent, and so is a reset. The message names
  `SET LOCAL` or `BEGIN` for one transaction. The client asks the proxy at each
  change, and makes it if the proxy shows that it keeps that setting for each client.
- **`listen`, `migrate apply` and the test of a hypothetical index** need the server
  session itself: for the subscription, for the lock that keeps two runs of
  `migrate apply` apart, and for the index. They are refused, the two commands with
  exit `4`. So is a subscription in the client.
- **SQL that you type or run from a file** is sent as it is. When it leaves something
  that other clients can get, the client, plain mode, `query`, `analytics` and
  `runbook` say so once it stays: at once, or when the transaction
  commits. The warning covers `SET`, `RESET`, `set_config`, `SET ROLE`,
  `DISCARD ALL`, `LISTEN`, `PREPARE`, temporary objects, session advisory locks and
  cursors `WITH HOLD`. There is none for `SET LOCAL`, `ON COMMIT DROP`, a transaction
  that was rolled back, or a setting that the proxy shows it keeps for each client.
  The warning reads the SQL, so it does not see what `EXECUTE`, a function, a procedure
  or a `DO` block does inside. To find out about the proxy it needs a second connection
  for a moment, and a full pool can hold back the result for up to 5 seconds, also
  after `Ctrl+C`. The warning then says "may". So it does when `query --output` gives
  up early, as at a second result set or a full disk, and the server is not done 5
  seconds later. The two waits can follow each other.

Ignatius does not read the admin console of PgBouncer. `pool-stats` and the
connection pool screen show the sessions that PostgreSQL itself lists, so connect
them to a database, and ask the console `SHOW POOLS` with `psql`.

What PgBouncer keeps for each client in transaction mode, tried with PostgreSQL
18.7 on 22 December 2026:

| Setting | PgBouncer 1.25.2 | PgBouncer 1.26.2 |
| --- | --- | --- |
| read-only | reaches other clients | kept, so `--read-only` works everywhere |
| `search_path` | reaches other clients | kept, and the client can change it. `--search-path` is still refused |
| `statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout` | reach other clients | reach other clients |

**Use PgBouncer 1.26 or later.** Older versions of Ignatius left read-only behind on
1.25. According to [its changelog](https://www.pgbouncer.org/changelog.html), read on
22 December 2026, version 1.26.0 keeps read-only from PostgreSQL 14 and the search
path from PostgreSQL 18. It keeps no time limit, so a `SET` of one that you type can
still reach other clients. The changelog also names `TimeZone`, `DateStyle`,
`application_name` and, from 1.20.0, `IntervalStyle` as kept. Changing these, or the
search path, in the client was not tried with PgBouncer itself.

Ignatius recognises a proxy by the process ID in the connection handshake, which
is not that of the server session. To find out what lasts, it opens a second
connection for a moment, and only when there is something that has to last. If the
pool has no session free for it, Ignatius cannot tell after 5 seconds and treats the
session as shared. A pooler that runs as several processes, or behind a load
balancer, can be taken for one in session mode if it does not rename prepared
statements. PgBouncer does so by default in both versions above, and not with
`max_prepared_statements = 0`.

Three other poolers were tried by hand on 28 December 2026, with PostgreSQL 18.7 and
without TLS. Ignatius told a shared session from one of its own on each of them:

| Pooler | Mode | What typed SQL leaves | `--read-only` or a time limit for a script |
| --- | --- | --- | --- |
| Supavisor 2.10.6 | transaction | everything reaches other clients, `TimeZone` too | refused, exit `4` |
| Supavisor 2.10.6 | session | nothing | works |
| PgCat 1.1 | transaction | it resets a `SET` after the transaction, so your own next statement does not have it either. `set_config`, `LISTEN`, temporary tables and advisory locks reach other clients | refused, exit `4` |
| Pgpool-II 4.3.7 | its own, one session for each client | nothing | works |

On all four, one data statement in `query` was held to `--read-only` and to its time
limit. Not tried: Odyssey, PgDog, Amazon RDS Proxy, and any of these with TLS.

## Production safety

A connection is classified only by `--environment`, never inferred from a host
name. When it is classified as production, anything that is not a read is held
back: refused in `query`, `export`, `analytics`, `bench` and
`plan-diff --analyze` unless `--allow-write` is given, and held
for confirmation in the client, where a statement that destroys data also needs the
database's own name typed.

In all of these but `bench`, `--read-only` also lets one `WITH`, `SELECT`, `TABLE`,
`VALUES`, `INSERT`, `UPDATE`, `DELETE` or `MERGE` statement run, because
PostgreSQL then refuses the write itself, with exit `7`. That suits a read the
keyword check mistakes for a write, such as a `WITH` query with `update` in a
string. Everything else still needs `--allow-write`: a script can switch
read-only off, `DO` and `CALL` can commit and start a writable transaction, and
the client, not the server, refuses `VACUUM` and its kind
([read-only](#what-read-only-does-not-stop)). `bench` does not accept it, because its runs share one session.

`profile-queries --reset` needs `--allow-write` on a production target too. With
`--read-only` it is always refused, since PostgreSQL resets the statistics in a
read-only session as well. The Query Performance screen follows the second rule,
and asks before every reset.

Behind a proxy that pools by transaction, `--read-only` works as described in
[connection poolers](#connection-poolers).

The classification reads leading keywords. It handles comments and writes hidden
in a common table expression, and it treats anything it does not recognise as a
write. `EXPLAIN` is a read, but `EXPLAIN ANALYZE` (in either the word form or the
parenthesised option list) executes its statement, so it is judged by that
statement: `EXPLAIN ANALYZE DELETE ...` is destructive. `SELECT ... INTO` creates
a table and counts as a change of structure. It cannot see inside a function, so
`SELECT wipe_all()` is a read as far as it can tell. The one function
it knows is `pg_terminate_backend`: a statement that calls it ends a session, and
asks first on production. `--read-only` does not stand in for that answer. **It is
advisory and is described that way wherever it appears.**

`notify` follows the first rule too: a production target refuses it with exit `2`
unless `--allow-write` is given, because what listens decides what a notification
does. `n` on the maintenance screen sends none there and points to the editor,
which holds a typed `NOTIFY` for confirmation.

The maintenance screen (`Ctrl+K >`) and the routine runner (`Ctrl+K (`) send
commands of their own, so they do not use that classification. On a production
connection these open a review that needs the exact database name typed:

- `VACUUM FULL`, `REINDEX` without `CONCURRENTLY`, and `CLUSTER`, whose exclusive
  lock can make readers wait;
- a routine call with rollback off, whose changes are kept.

Each approval covers one run on one connection, and nothing carries over to the
next. Other maintenance, and a routine call with rollback on, runs at once. The
CLI applies the same rule through `--confirm-production` on `maintain` and
`run-routine`; it has no `CLUSTER` command. `profile-routine` always needs the flag
there, and so does `runbook --allow-writes` when a cell that would run writes. On a
read-only connection `maintain` and the maintenance screen run nothing but the progress
view. Rollback undoes only what PostgreSQL can roll back, so a sequence a routine
advanced stays advanced.

Where a routine call runs depends on rollback:

- **Off**: on your own session. A function call ends after 30 seconds, or sooner
  when the session has a lower limit, and its changes are rolled back. A procedure follows the timeouts of the session, because it may commit by
  itself. The call is refused while a
  statement is running there, while a transaction is open or has failed, and
  when the session is read-only. The screen stays open until the call ends, and
  `Ctrl+C` asks PostgreSQL to cancel it. If the connection is lost, the screen
  says that it is unknown whether the changes were kept.
- **On**: on the object tree's connection when it is open. That session is
  read-only with a 30 second statement timeout, so PostgreSQL refuses an
  ordinary write even though it would be rolled back, and the screen says so. To
  try a routine that writes, use `ignatius run-routine`, which rolls back by
  default. The profiler's sample call uses the same connection, so it fails the
  same way, and the profile screen gives the reason. It does not call a function
  that returns `trigger` or `event_trigger`, and says so.

In both, and in the CLI, the server is asked first whether the session is inside
a transaction, and the call does not start if it is. A procedure that commits as
it goes keeps what it committed even if it then fails, and PostgreSQL does not
let it commit at all with rollback on.

A value given to the runner, to `run-routine` or to `profile-routine` is text that
PostgreSQL reads as the parameter's type. A polymorphic parameter takes its type
from the call, so:

- `anyelement`, `anyarray`, `anynonarray`, `anyenum` and the polymorphic ranges
  take a value only when another parameter of the same family uses a default
  that settles the type. Otherwise the call is refused before it is sent.
- `anycompatible`, `anycompatiblearray` and `anycompatiblenonarray` take the
  value as `text` when nothing else settles the type, as PostgreSQL does.
- A `VARIADIC "any"` parameter, and one of type `internal`, take no value.

A call is SQL text, and PostgreSQL chooses the overload that runs. Its choice can
differ from the routine you picked: it prefers `f(text)` to `f(anycompatible)`,
gives a procedure's `OUT` and `INOUT` parameters the same place in a `CALL`, and
reads `s.mood('ok')` as a cast when `s.mood` is also a type. When something else
in the schema has the routine's name, the call is therefore checked first. One
that would run another routine, or that PostgreSQL cannot decide, is refused, and
the CLI exits with `2`. Neither routine runs.

- When every value has a type and only one routine has exactly those types,
  PostgreSQL chooses that one, and nothing more is asked.
- Otherwise the server parses the call, with `NULL` in place of each value you
  gave, in a read-only transaction with `debug_print_parse` on. That adds two
  `parse tree` entries to the server's log, which hold types and any default
  expressions but none of your values.
- Before PostgreSQL 16 that answer leaves a `CALL` out. There, a procedure that
  shares its name is refused when it has a polymorphic parameter, or when it and
  another differ only in `OUT` against `INOUT`.
- A server that does not send the answer to the client, such as one behind a
  proxy that drops log messages, cannot settle it. The call is then refused.
- An overload created between the question and the call is not seen.
- With rollback off on production, the workbench asks the server after you
  approve the review, so a refusal can follow an approval. `e` puts the call in
  the editor without asking.

Maintenance works on the table you choose, or on the whole database when you
choose that. It never takes a missing name to mean the whole database. For the
whole database, `CLUSTER` covers only tables clustered before. The screen has no
`REINDEX` for a whole database; use `ignatius maintain reindex --database`.

It runs on the query connection, so an unqualified table name follows that
session's `search_path` and the command runs as its current role:

- **Time limits.** Ignatius sets none of its own. The connection's
  `statement_timeout`, `lock_timeout` and, from PostgreSQL 17,
  `transaction_timeout` apply, wherever they were set. The screen shows what
  PostgreSQL reports when the tab is opened. With no `lock_timeout`, a command
  waits for its lock as long as it takes, and new readers of the table queue
  behind a waiting `VACUUM FULL`, `CLUSTER` or `REINDEX`.
- **One at a time.** It does not start while a transaction is open there, or while
  a statement, an import or a routine call with rollback off is running there. No
  such call starts beside maintenance either. While it runs the screen stays open,
  and `Ctrl+C` asks PostgreSQL to cancel. The Live Progress tab reads on the
  object tree's connection, so it answers during a run. If that connection could
  not be opened, the tab waits for the run instead.
- **Stopping early.** A cancelled or timed-out `REINDEX CONCURRENTLY` can leave an
  invalid index behind. PostgreSQL's `REINDEX` page says how to remove it.

`ignatius maintain` also sets no limit of its own. A `statement_timeout` from any
level under [Connection parameters](#connection-parameters) applies, including
`[query] statement-timeout-ms`. With none, the limit of the server, database or
role applies. `ignatius run-routine` and `ignatius sync` follow the same rule.

`Ctrl+C` during `ignatius maintain` or `ignatius run-routine` asks PostgreSQL to
cancel the command, then waits for its answer:

- **Exit `8`**: PostgreSQL confirmed that it stopped, which also releases its
  locks. A command that finished first is reported as finished, with exit `0`.
- **Exit `4`**: the request could not be delivered, or a second `Ctrl+C` ended the
  wait before PostgreSQL confirmed. The message says that the command may still be
  running. `pg_cancel_backend` stops it.

`import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse` and
`plan-diff` answer `Ctrl+C` in the same way, and send no further statement:

- `migrate apply` rolls back the migration that is running. Those it had already
  applied stay.
- `runbook` still writes its report, with the remaining cells as skipped. What
  earlier cells changed stays.
- `export --output` leaves the rows it received in the `.partial` file.
- `export` to standard output prints nothing more. When some of the result is
  printed already, the message says so.

`Ctrl+C` during `restore-drill` ends `pg_restore` and drops the scratch database,
then exits `8`. It drops only the database that this run created, which it knows
by its identity and not only by its name. When another session renamed that
database, it stays and the message gives its new name. With `--keep` it stays, half
restored.
A second `Ctrl+C` stops waiting for the drop. When the drop is not confirmed, the
message names the database and the statement that drops it. A client that is
killed, or that loses its terminal, can still leave the database behind.

`ignatius listen` waits for `--timeout` seconds, 10 by default, and writes each
notification as it arrives, to standard output or to the `--output` file. The exit
code says how the wait ended:

- **Exit `0`**: it listened for the whole time.
- **Exit `8`**: `Ctrl+C` ended the wait early.
- **Exit `4`**: the server closed the connection, or did not answer within the
  connect timeout when the wait ended. Notifications may be missing, and
  PostgreSQL does not repeat them.
- **Exit `9`**: some are missing, because the program that reads the output was
  slower than the sender. Up to 10000 wait for it. Beyond that the oldest are
  dropped, and a warning says how many and where.

A path that cannot be written is refused with exit `2` before it connects. The table escapes control characters in a payload. `jsonl` and `plain` give
the payload exactly, so read them with a program rather than in a terminal.

Quitting the workbench does not stop work on the server. While your own work runs
there, the first quit therefore stays, says what still runs and how to cancel it,
and says that the server may still finish it. A second quit in a row always leaves
at once, also when the connection hangs. `Esc` or a click only closes the question.
Any other key closes it and does its usual work, and the end of the work closes it
too. A terminal sends a held key as many presses, so holding `Ctrl+Q` leaves. The
question covers a statement, a plan, a benchmark, a maintenance command, an import
and a transaction command. It also covers a routine call, a page of the data browser
and an analyzed plan comparison while their screen is open. It does not cover the
client's own reads, such as the object tree and completion. A closed terminal window and `SIGTERM` leave
without a question, and plain mode does not ask.

The first quit also stays while a tab holds SQL that quitting would drop, and says how
many tabs do. That is SQL that differs from what you opened or saved last, and that is not
in the history. Text that is back to where it started does not count.
SQL that a screen's generated SQL replaced in the editor counts until you undo that, also when
the generated SQL has run or was saved. Crash recovery does not keep it, because a normal quit is no crash.
SQL that ran counts too when the history is off or paused, when it holds a credential,
or when it is older than the 200 newest statements. A comment beside or below SQL that ran
counts, unless it ran with it. A `psql` command such as `\dt` does not.

A quit while a named query is being saved waits for the file. It leaves once the file is
written, and stays when it is not, with the reason on screen. Quitting again does not wait.
Closing a tab with such SQL, or the other tabs, asks in the footer too, and the same command
again closes them. Any other key takes the question back.

When the connection ends, the header and the footer say so within a second, whichever
screen used it last and also while nothing runs. An answer that is still on its way, and a
prompt or review that is open for the session, come first. A server or network that goes
silent without closing the connection is not noticed until something is sent.

The query benchmark (`Ctrl+K '`) wraps each run in `BEGIN` and `ROLLBACK` by default. `m` switches
rollback mode and never runs anything by itself. A statement that is not a read
is refused on a production connection in either mode, because a run that is
rolled back still holds its locks until then. With rollback off every run
commits, so it is refused in a read-only session too. Query A and Query B run one after the
other and B is skipped if A fails or is cancelled. Each run holds the session for its whole
length, so workbench statements, `\watch` iterations and other benchmarks wait
for it rather than landing between its `BEGIN` and `ROLLBACK`, and it waits for
them. Before its first `BEGIN` the session asks the server whether it is inside
a transaction, and the benchmark refuses to start if it is, because its
rollback would end that transaction. `Ctrl+C` requests cancellation of a running
benchmark (`Cancellation requested for the benchmark. The server may still be
running.`) using PostgreSQL's cancel connection (waiting for the server to close
the cancel socket within a bounded timeout) only while the timed statement is
executing, never during `BEGIN` or `ROLLBACK`, and stops further iterations via
a per-iteration flag. In rollback mode, a cancelled or failing iteration always
executes `ROLLBACK` before releasing the session so nothing commits. Failed
cancel delivery keeps cancellation pending so `Ctrl+C` can be retried; the
benchmark overlay stays open (`Esc` waits) until the run reports (or the
connection is lost), so no benchmark can be left running unseen behind a closed
overlay. Quitting Ignatius, which asks first, stops later runs, but a statement already executing
may still finish on the server. An analysed plan comparison (`EXPLAIN ANALYZE` in plan
diff) takes the session the same way and refuses to start inside a transaction
for the same reason. On a production connection it is refused for a statement that
is not a read. Its overlay can still be closed mid-run, the comparison
continues, and statements started afterwards wait for it. A workbench Cancel
pressed while a statement waits behind it cancels whatever the server is
running at that moment, which may be the comparison.

`--read-only` is the real control: it asks the server to refuse writes for the
session, and PostgreSQL enforces it. Where a [connection
pooler](#connection-poolers) cannot keep it, Ignatius refuses to connect.

### What read-only does not stop

PostgreSQL 14 to 18 carries out `VACUUM`, `ANALYZE`, `REINDEX`, `CLUSTER`, `CHECKPOINT`,
`ALTER SYSTEM`, `COMMIT PREPARED` and `ROLLBACK PREPARED` in a read-only session all the
same. So Ignatius refuses them there itself, in `query`, `runbook`, `bench`, plain mode
and the editor: with `--read-only`, a read-only profile, or
`default_transaction_read_only` on for any other reason. It asks the server first, so a
script that switches read-only off can run them. The exit code of `query` is `2`. With
`--output` it is `9`, as for every statement that fails there.

That check reads the first words of each statement. It does not see what a function or a
`DO` block runs, and PostgreSQL lets those run `ANALYZE` and `REINDEX`. Nor does it stop
what changes something outside the tables: `COPY ... TO` a file or program on the
server, `NOTIFY`, or functions such as `pg_switch_wal()`. Permissions are the control for
those.

## Query plans

`Ctrl+K l`, or the command palette's `Explain plan`, asks for structured plain
`EXPLAIN` for exactly the statement under the editor cursor. It does not execute
that statement, write history, or change normal result and machine-output
routes. The plan tree shows operation, relation or index context, estimated
rows, row width, startup and total planner cost units, and safe known facts.

`Ctrl+K a`, or `Analyze plan`, always asks for an explicit confirmation before
sending `EXPLAIN ANALYZE`. Analysis executes in the current session and
transaction, can have side effects, and is not automatically rolled back by
the client. Existing PostgreSQL permissions, transaction state, production
classification, and destructive database-name confirmation remain authoritative.
Actual startup and total time, rows, and loops are displayed only when supplied;
observed values are per-loop where PostgreSQL defines them. The slowest analyzed
node is marked using measured time, while a plain plan uses estimated cost.

Plan selection, expansion, collapse, hotspot/mismatch/scan/join/parallel/sort/hash/buffer/spill/filter
navigation (`plan-jump-hotspot`, `plan-jump-mismatch`, `plan-jump-seq-scan`,
`plan-jump-nested-loop`, `plan-jump-index-scan`, `plan-jump-parallel`,
`plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`,
`plan-jump-cte`, `plan-jump-bitmap-scan`, `plan-jump-aggregate`,
`plan-jump-merge-join`, `plan-jump-materialize`, `plan-jump-append`,
`plan-jump-limit`, `plan-jump-modify-table`, `plan-jump-function-scan`,
`plan-jump-tid-scan`, `plan-jump-window`, `plan-jump-multi-loop`,
`plan-jump-subquery-scan`, `plan-jump-setop`, `plan-jump-lock-rows`,
`plan-jump-values-scan`, `plan-jump-unique`, `plan-jump-result`,
`plan-jump-project-set`, `plan-jump-recursive-union`, `plan-jump-worktable-scan`,
`plan-jump-sample-scan`, `plan-jump-table-function`, `plan-jump-group`,
`plan-jump-memoize`, `plan-jump-incremental-sort`, `plan-jump-subplan`,
`plan-jump-index-only-scan`, `plan-jump-gather`, `plan-jump-merge-append`,
`plan-jump-anti-join`, `plan-jump-semi-join`, `plan-jump-outer-join`,
`plan-jump-heap-fetches`, `plan-jump-lossy-bitmap`,
`plan-jump-worker-shortfall`, `plan-jump-never-executed`,
`plan-jump-disk-spill`, `plan-jump-filter-discard`, `plan-expand-all`,
`plan-collapse-all`), and dismissal are local presentation state. They do not
issue another request, change the editor, alter the retained result, or add a
history entry. `DISPLAY_FACTS` retains `Shared Read Blocks`, `Local Read Blocks`,
`Temp Read Blocks`, `Exact Heap Blocks`, `Lossy Heap Blocks`, `Heap Fetches`,
`Single Copy`, `Cache Key`,
`Cache Mode`, `Cache Hits`, `Cache Misses`, `Cache Evictions`, `Cache Overflows`,
`Subplans Removed`, `Operation`, `Conflict Resolution`, `Command`,
`One-Time Filter`, `Run Condition`, `TID Cond`, `Sampling Method`,
`Table Function Name`, `Join Type`, and `Presorted Key` alongside planner conditions.
`copy-plan-summary`, `copy-plan-node`, `copy-plan-markdown`, `copy-plan-json`,
`copy-plan-csv`, `copy-plan-tsv`, `copy-plan-yaml`, `copy-plan-ndjson`,
`copy-plan-mermaid`, `copy-plan-dot`, `copy-plan-toml`, `copy-plan-xml`,
`copy-plan-html`, `copy-plan-ascii`, and `copy-plan-tree` format deterministic,
control-char sanitized plain-text outlines, node details, GitHub-flavored
Markdown plan tables, structured JSON plan reports, RFC 4180 CSV tables,
tab-escaped TSV tables, YAML 1.2 documents, NDJSON node lines, Mermaid
`flowchart TD` diagrams, Graphviz DOT `digraph plan` graphs, TOML 1.0
documents, entity-escaped XML documents, HTML `<table>` exports, fixed-width
ASCII box tables, or indented ASCII trees (bounded to `MAX_PLAN_JSON_BYTES = 1 MiB`)
and route strictly through the value-free opt-in `[clipboard] osc52 = true`
confirmation review. A malformed, failed, connection-lost, or bounded plan
response remains an unavailable or incomplete plan with a recovery action.

`plan-jump-heap-fetches`, `plan-jump-lossy-bitmap`,
`plan-jump-worker-shortfall` and `plan-jump-never-executed` need an
`EXPLAIN ANALYZE` plan; a plain `EXPLAIN` reports none of the fields they read.
They report what PostgreSQL measured, not a verdict: heap fetches are normal on
recently changed pages, lossy blocks mean the bitmap exceeded `work_mem`, a
shortfall means fewer workers were available at run time, and a never-executed
node may be correct (`LIMIT` reached, empty outer side, false one-time filter).
A node that never ran is not counted as a worker shortfall. A Gather run more
than once reports only its last execution's launched count, so an earlier
shortfall is invisible. Zero launched also happens when parallel mode is off at
execution (for example in a cursor). When the plan is truncated, an empty notice
says that only retained nodes were searched.

PostgreSQL 18.7 reports a parallel Bitmap Heap Scan's lossy blocks per worker
under `Workers`. `plan-jump-lossy-bitmap` adds them to the node's own count and
shows the sum as `Lossy Heap Blocks (workers)`. A server that reports no worker
counts may leave a lossy parallel scan unreported, so an empty notice means only
that the plan reports none.

## Server notice retention

After the driver connects, each query, export or plan observation window admits
at most 256 server notices and 1 MiB of retained UTF-8 severity/message/SQLSTATE
fields. Details, hints and contexts have 1 MiB of their own, so that they cannot push
out a message. A message, detail or hint over 64 KiB is shortened, and a detail or
hint that no longer fits is left out. The notice then counts once as shortened. A
context is cut at 1 KiB, innermost call first, and then ends in `[notice truncated]`.
One that no longer fits is `null`. Neither is counted.
`run-routine`, `profile-routine` and `maintain` give the same counts on stderr. When a routine
fails, the notices that came before the error are there too. Successful statement
drains do not replenish the whole-operation allowance; idle/metadata storage is
separately bounded and pending idle entries are charged to the next operation.
Later messages are counted as omitted rather than causing SQL replay, rollback,
automatic cancellation or a server-setting change. These are application
retention limits, not incoming-frame, aggregate-result or process-memory limits.

Client omission, shortening and abandoned-delivery counts use explicit exact,
lower-bound or unknown wording. Scripted formats keep stdout data unchanged.
`ignatius query` writes the messages themselves, such as `NOTICE` and `WARNING`,
to stderr as `psql` does, each with its detail and hint. The context, which is where
the notice was raised, is in the JSON only. With `--format json` they are the `notices` of the one
status object on stderr. JSON success adds that object when needed; a JSON error
keeps its existing single diagnostic object with additive `notice_report` and
`notices`.
Plain mode adds accounting before its next prompt/interaction or exit. A closed
or failed output stream does not establish that a report was visibly delivered.
Public payload-only stream/explain/connect compatibility APIs do not return
reports; first-party consumers use their report-carrying variants.

The TUI retains fixed pending counts and offers **Server notice retention** in
the palette. Its global badge yields to query/transaction facts and protected
reviews rather than reducing their 40x8 input/body/command geometry. Opening the
reader captures a snapshot and acknowledges nothing. Esc closes without
acknowledging; its active Enter/Activate command explicitly acknowledges only
that captured snapshot, with new loss kept pending. Insufficient reader geometry
refuses acknowledgement. Cancel keeps its existing running-query recovery path.
The latest source summary remains inspectable after acknowledgement. Known
counts from locally held opened attempts survive replacement, profile change
and ordinary quit, using captured identities; this does not include future or
racing server observations after the retirement boundary.
Counts cover observed messages, not complete server warning delivery or proof
that a person read them. Metadata/idle observations do not prove statement cause.

## Bulk import transactions

`ignatius import` and the interactive import wizard normally wrap COPY in an
Ignatius-owned transaction. The wizard uses the connected query backend.
Wrapped import requires autocommit and refuses before COPY if a transaction
is already active, failed or its state is unavailable. End a caller-owned
transaction before retrying. CLI import with `--no-transaction` leaves
transaction control with the caller.

Bulk import waits for the COPY row count and readiness on the same request.
This allows an unwrapped import in autocommit to report a deferred server
rejection before printing a success summary. Inside an open caller
transaction, its rows remain subject to the caller's commit or rollback.

`--dry-run` requires the wrapper and conflicts with `--no-transaction`. Its
row count is reported after PostgreSQL acknowledges rollback. COPY and commit
errors retain SQLSTATE when available and omit diagnostic text that could
contain input values. When PostgreSQL refuses the `COPY` before any of the file is
sent, as for a table that does not exist, its message is shown.

`ignatius import` and `ignatius export` read and write CSV, TSV and PostgreSQL
binary COPY data. `--format jsonl` and `--format sql` are refused with exit `2`
before the file is read or a connection is made, and no output file is created.
For JSON lines or `INSERT` output use `ignatius query --format ndjson` or
`--format insert`. To run a file of `INSERT` statements use
`ignatius query --file`. There is no JSON lines import.

CSV and TSV files have a header line unless `--no-header` is given. When every name
in it is exactly the name of one column of the table, and none comes twice, the names
are the column list of the `COPY`. So the order of the fields does not matter, and a
column that is not in the header gets its default. stderr says when the order differs
and which columns are left out. Otherwise the fields are loaded in the order of the
table, as `psql` does, and stderr says which names matched no column, or that none did. That is refused
with exit `2`, before `COPY` starts, when the number of names is not the number of
columns, or when a name belongs to another column than the one at its place, also if it
differs only in case, quotes, spaces or punctuation. PostgreSQL refuses a header that
names a generated column; without one, generated columns do not count. Values for an
identity column are taken from the file, as `COPY` does. `--no-header` always loads in
the order of the table. A byte order mark before the first name is ignored. The
import wizard always loads by the names in the header, and PostgreSQL refuses one that
is no column. A TSV import
skips the first line on every supported version and reports that on stderr. A
TSV export with a header needs PostgreSQL 15, where `COPY` gained `HEADER` for
the text format; on 14 it is refused with exit `2` before `COPY` starts
([PostgreSQL 15 release notes](https://www.postgresql.org/docs/15/release-15.html),
checked 21 December 2026).

A TSV file is what `COPY` calls the text format, so NULL is `\N` in both
directions, an empty field is an empty string, and a `\N` in the data is written
as `\\N`. A file from `COPY ... TO` or `psql` can be imported as it is, and an
export with the default options reads back unchanged. For a file whose empty
fields mean NULL, such as one from a spreadsheet or from `ignatius query
--format tsv`, pass `--null ''`. In CSV an empty field is NULL and `""` is an
empty string.

`--delimiter` takes one ASCII character, or `\t` for a tab, and applies to CSV
only. Anything else, and a delimiter for TSV or binary, is refused with exit `2`
before a connection is made. Without it a CSV import splits at commas. When the
header line holds no comma outside quotes but does hold tabs, semicolons or
pipes, the import splits at those and says so on stderr. The lines below the
header are never used to guess, and with `--no-header` it is always a comma.
The import wizard chooses in the same way and imports with the delimiter of its
preview.

`ignatius import` takes `--table name` or `--table schema.name`, with double
quotes around a part that contains a dot or spaces. When `--schema` is omitted,
an unqualified table defaults to `public`. Passing an empty `--schema` or a
`--schema` that disagrees with a qualified `--table` (including `--schema
public --table other.name`) is refused with exit `2` before reading the file or
connecting. Malformed names are refused in the same way.

`ignatius import` reads a file as it sends it, so the size of the file is not
limited by memory. Two reads do hold everything in memory: an import from a pipe,
and the preview of the import wizard. `ignatius export --output` writes as it
receives, and so does an export to standard output. **A script that reads one from
a pipe must check the exit code**: an export that fails after it began to print
leaves a part of the result there, and says so. A result under 64 KiB is printed
whole or not at all, and `--output` gives its file the final name only when it is
complete. A slow reader keeps the query open on the server, where
`statement_timeout` counts that time too. When the program reading an export stops
early, as `head` does, the query still runs to its end and the exit code is `0`.

`ignatius export` takes one query or one table. Text that opens with `SELECT`,
`WITH`, `VALUES (` or `TABLE name`, in any case and behind comments or
parentheses, is a query. Anything else names a table. A name that opens with
`"` or holds a dot is read by PostgreSQL as typed, with its case folding and an
optional column list. Any other name is matched exactly, including its case. An
unclosed quote or comment, or a second statement, is refused with exit `2`
before a connection is made. On a production-classified target, so is a query
that does not read as a read, unless `--allow-write` or `--read-only` is given
([production safety](#production-safety)). A table is always a read.

For production-classified targets, the wizard shows the database,
destination and commit or rollback intent. Type the exact database name and
accept to run either mode. Each approval is specific to one import and one
query session. The CLI requires `--confirm-production` for these targets.

The wizard requires a completed preview. An unreadable source or invalid
UTF-8 preview clears cached data and shows the file error. If the file
becomes unreadable after preview, the wizard stops before COPY and returns
to the source step. A readable header-only CSV remains a valid zero-row
import.

## Backup and restore

`ignatius backup`, `restore` and `restore-drill` run the `pg_dump` and
`pg_restore` that come first on `PATH`.

**Connection.** The tools get the resolved target: every host and port,
`target_session_attrs`, the connect timeout, and the TLS policy with its
certificate files. `--dry-run` prints all of it, with the password as
`[redacted]`. `PGSERVICE` and `PGHOSTADDR` are not passed on, because they would
override it. With several hosts and a password file, the tool gets the file and
finds the line of each host.

| `sslmode` | `sslrootcert` | What the tools check |
| --- | --- | --- |
| `verify-full` | a file | that file |
| `verify-full` | not set | the trust store of the tools' OpenSSL, through `sslrootcert=system`. This needs client tools 16 or later; older ones are refused |
| `verify-ca` | a file | that file |
| `verify-ca` | not set | refused: libpq uses the system's store only with `verify-full` |
| `require` | any | encryption. With a root certificate libpq also checks the chain |

Both refusals exit `6` before anything is sent. The trust store of OpenSSL can
differ from the one that Ignatius itself uses, above all on macOS and Windows.
When only the tools reject a certificate, pass `sslrootcert`.

**A backup is complete or absent.** It is written to `<output>.partial`, readable
by its owner only on Unix (`0600`, or a `0700` directory), and renamed when
`pg_dump` has succeeded. After a failure or `Ctrl+C` the partial file is removed
and an earlier backup is unchanged, also with `--force`. A process that was
killed can leave the partial file, and the next backup then asks you to remove
it. `--force` replaces a file, but never a directory with something in it.
`--schema` and `--table` take a name, matched exactly with its case. A table name
with a dot or an opening `"` is read by `pg_dump` as typed.

**A restore is not one transaction.** `pg_restore` goes on after an error, and
what it did stays. The message then says that the database may hold only a part
of the archive. On a production-classified target `restore` needs
`--confirm-production`, and a read-only connection is refused, also for
`restore-drill`.

**`--create`** restores into the database named in the archive. The target is only
where to connect first, for example `postgres`. It is refused when that database
already exists, because `pg_restore` would then restore into it, and together
with `--clean`, which would drop it.

**Server older than the tools.** From version 17 `pg_restore` sets
`transaction_timeout`, which PostgreSQL 14, 15 and 16 do not know. That one error
is expected. The restore or drill succeeds when `pg_restore` counted no other
error, and fails otherwise. `restore --create` is refused in this combination.
Checked with `pg_restore` 18.7 on PostgreSQL 14.25 on 24 December 2026.

| Exit code | `backup` and `restore` |
| --- | --- |
| `2` | refused, or the tool is not installed |
| `4`, `5`, `6` | the server could not be reached, rejected the login, or TLS failed |
| `7` | the tool reported any other error |
| `8` | cancelled with `Ctrl+C` |
| `9` | the backup is complete but could not be renamed, or `pg_dump` wrote nothing |

## Binary sync transactions and diagnostics

`ignatius sync` and `ignatius seed` discover permanent and unlogged user
tables and their dependencies. Schema filters operate within that scope.
A partitioned table is one table: its partitions are not listed, and its rows
go to whatever partitions the destination has. A classic inheritance parent
stands for its own rows only.

`--table` takes `name` or `schema.name`, exactly as PostgreSQL stores it, and
stands for one table. A name that fits none or several, a partition, and a
schema without tables are refused with exit `2`.

Before `sync` writes anything, it compares both sides and refuses with exit `2`:

- **Different columns**: a table that is missing on the destination, or whose
  set of column names, types or generated expressions differs. The order may
  differ, because each value goes to the column of the same name. PostgreSQL
  computes generated columns itself. Identity values are copied as they are.
- **Triggers on the destination** that the copy or the truncation would run,
  because they can change the rows. `--allow-triggers` lets them run, and the
  report then names them. Disabled triggers and foreign keys do not count.
- **Row-level security** that applies to the role on either side, because rows
  would be missing. Connect as the owner or as a role with `BYPASSRLS`.
- **`regclass`, `regconfig` and similar columns**, whose binary form is an
  object id of the source server.
- **A foreign table as a partition** of a destination table.

A dry run with `--target` makes the same checks in a read-only transaction.

All tables are read in one `REPEATABLE READ` snapshot of the source, so they
agree with each other. For that time the source holds `ACCESS SHARE` locks,
which block `ALTER TABLE` and `TRUNCATE` there, and its vacuum cannot remove
newer dead rows. The role needs `SELECT` on each whole table.

Without `--truncate`, the rows are added to those already on the destination.
Tables outside the selection keep their rows unless `--cascade` empties them.

`sync` does not advance sequences. Its report names the sequences that belong
to the copied tables. Set them with `setval()` before the destination gets new
rows, or an insert can fail with a duplicate key. The same holds after
`ignatius seed --insert`, which gives its own values to integer keys.

`ignatius sync` runs all destination writes in one PostgreSQL transaction.
It requires an idle destination in a different database and reports success
after commit is acknowledged. `--truncate` truncates the selected tables
together. An omitted foreign-key dependent causes a refusal unless
`--cascade` explicitly includes it. Empty plans start no destination
transaction.

Appends and truncation require `--confirm-production` for a
production-classified destination. An unconfirmed write stops before the
source or destination authenticates or connects. Dry runs are available
without that confirmation. `--target @profile` uses the profile's
environment. For a literal destination, use `--target-environment`.
The `--environment` and `--read-only` options are about the source. A sync that would
write is refused with `--read-only`, and with `--environment production` when nothing
classifies the destination.

`--statement-timeout` limits only the source. The destination takes its limit
from its own address or profile, or from the configuration. With none set, a
table can take as long as it needs to copy, and a truncation waits for its lock.

`Ctrl+C` asks both servers to cancel, rolls the destination back and waits for
their answers:

- **Exit `8`**: both confirmed that they stopped, so no lock or queued request is
  left and nothing was committed. Without `--target`, only the source has to.
- **Exit `4`**: a request could not be delivered, a connection failed, or a second
  `Ctrl+C` ended the wait. The message says where a statement may still be
  running. Nothing is committed, because the commit was not sent.
- **After the commit was sent**, it can no longer be cancelled, and the message
  says so. The sync waits for the answer and reports it as usual. A second
  `Ctrl+C` ends the wait with exit `4` and says that the outcome is unknown.

If a transfer fails, the destination transaction rolls back. If PostgreSQL
does not acknowledge rollback or the outcome of commit is unknown, check
the destination before another attempt.

`ignatius sync` reports the source or destination phase for failures during
binary COPY, the source dry-run count, destination truncation and commit.
It names the table, keeps a validated SQLSTATE when available and omits server
and driver text that could contain copied values.

`sync`, `seed` and `run-routine` check that `--output` can be written before they
connect, and refuse with exit `2` if not. If the report still cannot be written
after a commit, for example on a full disk, the exit code is `9` and the message
says that the work is committed.

## Synthetic seed writes

`ignatius seed --insert` requires `--confirm-production` for a
production-classified target. An unconfirmed insert stops before
authentication or connection and leaves the report path untouched.
Fixture rendering without `--insert` remains available without
production confirmation.

Direct inserts require an idle session and commit all generated INSERT
batches together. A failed batch rolls back the owned transaction.
Check the target before retrying if the rollback or commit outcome is
uncertain. The CLI success count comes from PostgreSQL after commit.
The fixture report still describes the generated rows, and SQL export
includes its own `BEGIN` and `COMMIT`.

With `--insert`, integer keys and identity columns start after the highest value
in the table. Tables that a foreign key of several columns connects go on from the
highest of their values together, so their numbers can have a gap. The rendered script
always starts at 1. Generated columns are left to PostgreSQL. Values fit the length of
`varchar(n)` and the precision of `numeric(p,s)`.

`seed` has values for integer, `numeric`, `real`, `double precision`, `money`,
`boolean`, `uuid`, date, timestamp, text and enum columns, and for domains over
them. With `--insert`, any other type, such as `jsonb`, an array, `inet` or
`interval`, is refused before anything is inserted, and the column is named.
Without it, the command warns on standard error. These can still make
PostgreSQL reject the insert, which then rolls back and names the table: a
`CHECK` constraint, an exclusion constraint, a unique index on most expressions or
on an expression with a `WHERE`, a partition key outside every partition, and a
foreign key to a table that is not part of the run or gets no rows in it.

**Primary keys and unique keys** do not repeat in a run, whatever their type. That covers
unique constraints, unique indexes, one on `lower(email)` included, and keys of several
columns. A row that repeats one gets another value:

- A column that makes up its value draws again, and then counts: `sample_code`,
  `sample_code_2`. The text stays as short as the column asks. A code such as `char(2)` gets
  a number with letters, such as `0a`.
- Foreign keys and enums take the next combination that no row has.
- If nothing is left, such as for a unique enum of three labels, a column that can be empty
  stays empty. Otherwise the table gets fewer rows. A notice on standard error says which
  and how many.
- A unique index with a `WHERE` leaves rows out. If it reads a text, a number or a date, such as
  `WHERE deleted_at IS NULL`, a row with a repeated key stays once nothing else is left. If it
  reads only flags or enums, such as `WHERE is_default`, the table gets fewer rows.
- With `--insert`, `seed` looks the new keys up in the tables, and avoids those that are
  there. So the same command can run again with the same `--seed`. Another insert at the
  same moment can still take a key. Where the role may insert and not read, a notice says so,
  and PostgreSQL rejects the rows if a key is there already.

The same `--seed` gives the same rows for the same tables. With `--insert` they also depend
on the keys that the tables hold.

**A primary key that holds foreign keys of one column** to other tables does not repeat in a
run:

- An ordinary join table such as `user_roles (user_id, role_id)` draws each parent at
  random. A row that draws the primary key of an earlier one takes the next combination of
  parents that is free. The same holds with other columns in the key, such as a date.
- A table that shares the primary key of its parent, such as `profile (user_id)`, gets one
  row for each parent.
- If no combination is left, the table gets fewer rows, and a notice on standard error says
  how many. That happens when the parents have few rows, or are not part of the run: `seed`
  does not read the rows of a parent that `--table` leaves out, and uses the value `1` for
  it. Name the parent with `--table` as well to get more rows.
- `seed` does not know the value of a generated column in the key. Where no combination is
  left, the row stays as it was drawn, because that value can still make it another one.

The same holds for a unique key that holds foreign keys.

A foreign key of several columns gets its values from one parent row:

- **Keys that share a column**, such as the tenant of a user and of a group, get parent
  rows that agree on it. Two keys on the same columns are filled as well.
- **When the primary key is made of parents**, each combination of parent rows is taken
  once. If `seed` finds fewer combinations than `--rows`, the table gets fewer rows, and a
  notice on standard error says how many before anything is inserted. A random tenant for
  each user and each group often gives that.
- **A key to its own table** points at a row above. The first row stays empty, or is its
  own parent where the key cannot be empty. A row whose primary key holds the key is
  always its own parent.
- **A cycle**: a key to a table that is filled later stays empty where it can, with a
  notice. Where it cannot, it works when both keys count up, and the key must be
  `DEFERRABLE INITIALLY DEFERRED`. PostgreSQL rejects it otherwise.
- **A parent that `--table` or `--schema` leaves out**: the key stays empty where it can.
  Where it cannot, its columns count up, and PostgreSQL rejects the rows if the parent does
  not hold these values. A notice says which of the two it is.
- **A generated column in the key**: PostgreSQL computes its value, so `seed` takes only the
  other columns from one parent row. That fills a table whose parent computes the same value,
  such as a fixed kind. Where only the parent computes the column, the key stays empty if it
  can. PostgreSQL rejects the rows if the value does not fit. A notice says so.
- **No parent rows that agree**: `--insert` is refused before anything is inserted, and the
  keys are named. The script is still written, with a notice that PostgreSQL will reject
  it. When all columns of these keys count up, the insert is tried, because parents from
  before the run can fit.

A foreign key of one column can still be violated where a key of several columns gives that
column its value and the parent row does not refer to the same table.

## Schema comparison and DDL scripts

`ignatius diff` and the schema diff screen (`Ctrl+K k`) compare tables, columns,
constraints, indexes and sequences, each by name and definition. Names must match
exactly, upper and lower case included. A schema that does not exist is refused.

- **Direction**: the script changes the source schema into the shape of the
  target schema. `--source-schema public --target-schema reporting` writes a
  script for `public`. With `--target2`, run it on the first target.
- **Not compared**: column order, names, validation and inheritance of `NOT NULL`
  constraints, names of sequences behind identity columns, views, functions,
  triggers, rules, types, collations, operators, text search objects, row-level
  security, partitions and inherited tables, foreign tables, objects of extensions,
  comments, owners, privileges, storage settings, `UNLOGGED`, `CLUSTER`, replica
  identity, statistics objects and values of sequences. Every output,
  JSON included, carries this list. It also names the tables it left
  out for that reason, and the types, functions and views that only the target has.
- **What the script does to data**: it drops tables and columns that the target
  does not have. The partitions of a dropped table go with it, and the script names
  them. A dropped column takes its statistics objects with it, and the same column
  of tables that inherit it. A type is changed without a cast where PostgreSQL allows
  it, so a text that is too long stops the script. Where a cast is needed, or where
  the new type keeps fewer digits after the decimal point, such as `numeric(5,0)` or
  `timestamp(0)`, a comment says that values can be shortened or rounded. A generated column whose expression changed is dropped and added
  again, because PostgreSQL cannot change it. A new identity column starts at its
  first value, so move its sequence past the existing rows; the script says where.
  It does not use `CASCADE`: if a view or another object still needs something,
  the script stops and its transaction rolls back.
- **Not possible**: PostgreSQL cannot change how a table is partitioned. The
  script says `NOT DONE` there.
- **Two server versions**: some versions write the same definition in another
  way, which then shows as a difference.

`ignatius ddl` writes the statements that make a schema or one object, in an order
that runs. It is not a complete copy. The script and standard error name what it
found and did not write, such as an aggregate, a range type or a tablespace, and
what it needs from elsewhere, such as an extension. It never holds data, current
values of sequences, owners or privileges. For a complete copy use
`ignatius backup`.

## Export

`--output` streams a result into a file. Supported formats: **csv, tsv, ndjson
and insert**. json, markdown and the aligned table are refused for this route;
their current encoders use buffered results. Streaming avoids retaining the
entire result. Individual values, rows and driver frames still use memory;
there is no whole-process memory ceiling.

Buffered CSV, TSV, NDJSON, Markdown and INSERT keep stdout as data and report
one stderr line per truncated result set, using retained versus received rows.
Result-set ordinals exclude command-only statements. A successful prefix keeps
its disclosure before a later query error; the actual error/exit code is
preserved. Table and JSON already carry their in-band counts. Successful query
execution remains exit zero even when client retention is explicitly limited.

`--format json` and `ndjson` refuse a result in which two columns have the same
name, with exit `2`, because a JSON object keeps one value for each name. Give each
column a name with `AS`. The refusal comes after the SQL was sent, as the names are
not known before. The JSON copies and exports of the Results pane refuse it too, and
so do its YAML and TOML copies.
`csv` and `tsv` keep every column.

`ignatius analytics --format parquet` holds the result in memory, up to
`query.max-buffered-rows`, 10000 by default. When that does not hold every row it
writes no file and exits `9`. `analytics` reads one result set and refuses more.

`--format insert` is deliberately explicit: it requires a non-empty
`--insert-table TABLE` and rejects `--no-header`. `TABLE` is `name` or
`schema.name`. The first dot ends the schema, so a table `a.b` without a schema needs
double quotes: `'"a.b"'`. Each part
and every result column are quoted as identifiers; NULL becomes SQL `NULL`; and every non-NULL
cell is emitted as an escaped PostgreSQL text literal. The client does not infer
source types. Duplicate column labels and NUL-containing text are refused
before output, and multiple result sets become separate INSERT statements.
`--insert-table` is refused with every other format. Review generated SQL before
executing it; the client writes data and never executes the statements it emits.

The writer reserves `<path>.partial` exclusively. An existing partial stops the
export in both modes. Wait for an active writer to finish or choose another
destination. Inspect a leftover partial before moving it. The writer flushes,
syncs and closes its partial before publishing it. Default publication uses an
atomic move that preserves a destination created during the export. A filesystem
that refuses that move leaves the partial available for recovery. `--force`
authorizes atomic replacement of a regular file after successful writing. A link,
a directory, a device such as `/dev/null` or a pipe is refused, with and without
`--force`, for every `--output` that writes this way. `index-advisor`, `listen`,
`maintain progress`, `mask-rules`, `pool-stats`, `profile-queries`,
`profile-routine`, `run-routine`, `seed`, `sync` and `wal-stats` write straight to
the path instead: with `--force` they write to a device or through a link, and a
failure can leave a part of the report.

An interrupted export exits 9 and leaves the partial file. Progress counts only
complete row encodings accepted by the writer. When the partial-file flush
succeeds, the existing written-row count is reported. If it fails, the message
states that the file's row count is unconfirmed, separately from accepted-row
progress. Best-effort buffered recovery is preserved. A partial file may contain
an incomplete final row; inspect it before continuing. No database write outcome
or automatic retry is inferred from a file failure.

The bulk `ignatius export --output` command writes COPY chunks to the
exclusively owned partial as they arrive. A zero-byte result reserves the
file on confirmed success. The final name is published after PostgreSQL
confirms the same request's command completion and readiness, and the
file is flushed and synced. Individual COPY frames and buffers use memory.
The stdout route prints as it receives and holds back the last part, up
to 64 KiB, until the same confirmation.

A server failure preserves any existing final file. After data has arrived, the named route retains the partial and
reports its path for inspection. The diagnostic retains SQLSTATE when
available and omits server-controlled text that could contain result
values or query inputs.

`Ctrl+K e` in the client writes **what is on screen** through a small
save-as flow. A searchable format palette offers CSV, TSV, JSON, NDJSON and
Markdown, names the retained and filtered row scope, and opens the path prompt
only after a format is chosen. The selected format wins even when the path has
no familiar extension; the client never guesses from the filename. No file is
created while the palette is open or while the path is being edited. For a
future complete streaming export, choose `--output` before execution. No
completed statement is automatically replayed to recover discarded rows.

## Interactive clipboard copy

`Ctrl+K c` copies one selected text cell from the retained interactive result.
The action is also available from the cell inspector and command palette. It
preserves source-row identity through local filtering and sorting, leaves
printable `c` as editor input, and never reruns SQL.

The route is opt-in: `[clipboard] osc52 = false` is the default, and
`[clipboard] osc52 = true` permits the confirmed value to travel through the
terminal as an OSC 52 write. Clipboard acceptance is unconfirmed after the
write and flush. It never reads or clears the destination, and the
terminal, SSH path, or multiplexer may observe or retain the value.

SQL NULL, stale selections, values over 1 MiB of UTF-8 bytes, disabled or
unsupported transport, and write failures send nothing and state the next
action. Empty text is distinct from NULL and is copied as zero bytes. This is
interactive-only: plain, CSV, TSV, JSON, NDJSON, history, export, and SQL
editing do not emit OSC 52 sequences or inherit the copy action.

## Interactive result grid

Feature 014 adds a local result view without changing the query protocol or the
scripted output contract. With Results focused, `Ctrl+K g` opens searchable
controls for:

- stable ascending or descending sorting of retained rows, with a cycle back to
  original server order. Numbers, `money` and `interval` sort by value, an `interval`
  in each of the four `IntervalStyle` settings;
- source-column visibility, including duplicate names identified by position;
- bounded per-column widths and a frozen first visible column for wide results;
- optional server-described type labels, with `unavailable` shown when the
  description cannot be accepted; and
- reset to automatic widths, all source columns, original order, and the initial
  horizontal position.

Sorting and column shaping never rewrite SQL, rerun a statement, fetch a page, or
alter `ResultSet.rows`. The selected source row remains the selected record
through a local reorder. Type labels are obtained after a successful row-bearing
execution by a parse/describe request; a failed or mismatched description leaves
values and success status unchanged. Partial metadata is represented as partial,
not inferred from text.

The local view is interactive-only. CSV, TSV, JSON, NDJSON, Markdown, table
output, streaming export, history, and the editor continue to use server order,
server values, and their existing contracts. The grid degrades to words and
ASCII separators when colour or Unicode styling is unavailable.

## Result-grid quick-stats and query-ready copy

- **Result-grid navigation and direct controls (`jump-to-column`, `jump-to-row`,
  `sort-result-column`, `toggle-freeze-column`, `reset-result-view`,
  `hide-result-column`, `show-all-result-columns`)**: Purely
  client-side Result grid navigation and view controls operate over the current
  retained rows without rerunning SQL. `hide-result-column` hides the selected
  column cleanly while keeping at least one visible column, and
  `show-all-result-columns` restores all hidden columns without resetting sort,
  widths, or freeze state. `jump-to-column` lists up to
  `MAX_COLUMN_JUMP_ENTRIES = 512` source columns with type names and sanitized
  single-line cell previews from the selected row (bounded to
  `MAX_COLUMN_JUMP_PREVIEW_WIDTH = 40`) and automatically unhides a jumped
  column; `jump-to-row` accepts 1-based visible row numbers (with optional `#`
  prefix and `,` separators such as `1,420`) over currently filtered and
  sorted rows.
- **Column quick-stats (`ColumnQuickStats`)**: When enabled (`toggle-column-stats`
  via the Command Palette, `[keys]`, or `Ctrl+K g`), the Results pane displays a
  1-line summary bar over currently visible retained rows with total rows,
  non-NULL count, NULL count, and distinct non-NULL cardinality capped at
  `10,000` (`MAX_QUICK_STATS_DISTINCT`). Numeric summary fields (`min`, `max`,
  `sum`, `avg`) appear only when `non_null > 0` and every non-NULL cell parses as
  a finite `f64` (mixed text/numeric columns never skip strings). The bar omits
  itself when inner pane height lacks spare room.
- **Query-ready copy builders**: `insert-where-clause` (`WHERE "col" = 'escaped'`
  or `WHERE "col" IS NULL`), `insert-in-list` (`"col" IN (...)` over distinct
  non-NULL visible/retained values in encounter order, capped at `200` values
  and refusing empty non-NULL sets), and `insert-row-sql` (`INSERT INTO ...
  VALUES (...)` using a safely inferred single-table target or `"table_name"`
  placeholder) insert escaped SQL into the active editor as one undo step
  without executing SQL, quoting identifiers and refusing NUL bytes or payloads
  over 1 MiB. `insert-row-sql`, `copy-table-insert-sql`, `copy-row-copy-stdin`,
  `copy-table-copy-stdin` and the keyed `insert-row-update-sql`,
  `insert-row-delete-sql` and `insert-row-upsert-sql` drafts name the source
  table's columns, not result aliases, and refuse when a named column is not
  one plain column of that table or would be named twice. A keyed `DELETE`
  names only its key column. The `UPDATE` and the `DELETE` are keyed by the whole
  primary key, which they read from the server first. Where the table has none,
  the result lacks a part of it, other tables inherit from the table or the
  server cannot be asked, they are keyed by the selected column and start with a
  comment that they may match several rows. A unique key that is no primary key
  is not used. With no single source relation (such as a
  join, set operation, CTE or no `FROM`) they keep the `"table_name"`
  placeholder beside the result labels. Feature 172 adds
  `copy-table-upsert-sql` (keyed by the cursor column, same source column rule),
  `copy-table-typed-values-cte` and `copy-table-create-table-sql` (which falls
  back to `"table_name"` and the result labels instead of refusing), all over at
  most 200 displayed rows with hidden columns left out. Their limits: the upsert
  key is assumed unique and PostgreSQL rejects the statement when no matching
  unique index exists, or when a column is generated or `GENERATED ALWAYS`
  identity. Types are bare `pg_type` names with no typmod, so `numeric(12,2)`
  becomes `numeric`, and a domain column is described as its base type. A user
  type must be on the reader's `search_path`, and a same-named type found
  earlier on it would be used instead. `CREATE TABLE` carries no `NOT NULL`,
  defaults, keys or indexes. Pseudo-types (such as `record` and `anyarray`) and
  types that accept no input (such as `pg_node_tree`) are refused. Values are
  the server's text under the session's output settings, so read them back with
  compatible `DateStyle`, `IntervalStyle` and `lc_monetary` settings. Their
  literals read the same whether `standard_conforming_strings` is on or off.
  With `extra_float_digits` below 1, `float4`, `float8` and geometric values
  are rounded text: the upsert is refused for a result received that way (reset
  the setting and run the query again) and the other two reviews say so. The
  `insert-row-update-sql` and `insert-row-upsert-sql` drafts are refused the
  same way, as is `insert-row-delete-sql` with such a key, and the reviewed
  cell `UPDATE` with such a primary key. Data Browser
  `UPDATE` and `DELETE` drafts are refused the same way for a page read on the
  session connection. Known limitation: the `INSERT` and `COPY` drafts and
  exports, the cell and row `WHERE` predicate drafts and copies, and the other
  row and table copy formats are not refused and carry the rounded text. Only
  the app's own setting control is tracked, so a typed `SET extra_float_digits`,
  or a role or database default below 1, loses the same precision without a
  refusal or caveat, and so do floats inside composite or other user types.
  `copy-row-json`, `copy-row-csv` (RFC 4180 two-line CSV),
  `copy-row-tsv` (sanitized two-line TSV across visible columns),
  `copy-row-markdown`, `copy-row-yaml` (YAML 1.2 key-value mapping across
  visible columns, with quotes around text that YAML 1.1 or 1.2 reads as a number), `copy-row-html` (vertical HTML-escaped `<table>` marking NULL
  cells as `<em>NULL</em>`), `copy-row-toml` (single-row TOML 1.0 key-value
  document commenting NULL fields as `# key = null`), `copy-row-xml` (XML
  `<row>` element with entity-escaped values and `null="true"` attributes),
  `copy-table-markdown`, `copy-table-csv`,
  `copy-table-json`, `copy-table-tsv` (sanitizing embedded tabs, CR, and LF to
  spaces for safe spreadsheet paste), `copy-table-ndjson`,
  `copy-table-insert-sql`, `copy-table-values-cte` (PostgreSQL
  `WITH sample (...) AS (VALUES ...)` CTE), `copy-table-yaml` (bounded YAML
  1.2 sequence of mappings across visible rows and columns),
  `copy-table-columnar-json` (bounded columnar JSON object mapping visible
  column names to ordered cell arrays with JSON `null`), `copy-table-html`
  (bounded HTML-escaped `<table>` markup marking NULL cells as
  `<em>NULL</em>`), `copy-table-sql-values` (standalone bounded PostgreSQL
  `VALUES (...), (...)` tuple stream), `copy-table-toml` (bounded TOML 1.0
  `[[rows]]` array of tables commenting NULL fields as `# key = null`),
  `copy-table-xml` (bounded XML `<table>` document marking NULL cells as
  `null="true"`). The XML forms write a line break or tab as a character reference, and
  the HTML forms write a line break as `<br>`. Other control characters become a
  visible escape such as `\x1B`. Also `copy-row-sql-values` (single-row escaped SQL `VALUES (...)`
  tuple), `copy-row-ascii` (single-row vertical ASCII `+---+` box table),
  `copy-row-psql-expanded` (single-row `psql \x` expanded record),
  `copy-row-copy-stdin` (single-row PostgreSQL `COPY ... FROM STDIN;` text block),
  `copy-table-ascii` (bounded plain ASCII `+---+` box table),
  `copy-table-psql` (bounded classic `psql` aligned table with `(N rows)` footer),
  `copy-table-psql-expanded` (bounded `psql \x` expanded `-[ RECORD i ]` records),
  `copy-table-copy-stdin` (bounded PostgreSQL `COPY ... FROM STDIN;` text block),
  `copy-column-values`, `copy-column-distinct-values` (encounter-order
  deduplicated non-NULL column values), `copy-column-json-array` (row-ordered
  JSON array preserving SQL `NULL` as JSON `null`),
  `copy-column-sql-literals` (comma-separated distinct non-NULL SQL string
  literals), `copy-column-markdown-list` (deduplicated non-NULL column values as
  Markdown `- ...` bullets), and `copy-column-in-list`
  (capped at `MAX_TABLE_COPY_ROWS = 200` / `DEFAULT_IN_LIST_MAX_VALUES = 200`
  and 1 MiB) serialize retained data cleanly and route strictly through the
  value-free opt-in `[clipboard] osc52 = true` confirmation review, while
  `insert-cell-not-equal-clause` (negated cell `WHERE "col" <> ...` or `IS NOT
  NULL`), `insert-cell-ilike-clause` / `insert-cell-not-ilike-clause`
  (wildcard-escaped `WHERE "col" [NOT] ILIKE '%...%' ESCAPE '\'` for non-NULL,
  non-empty cells), `insert-cell-like-clause` / `insert-cell-not-like-clause`
  (case-sensitive wildcard-escaped `WHERE "col" [NOT] LIKE '%...%' ESCAPE '\'`
  for non-NULL, non-empty cells), `insert-cell-prefix-clause` /
  `insert-cell-suffix-clause` (case-sensitive wildcard-escaped prefix
  `'escaped%'` and suffix `'%escaped'` `LIKE` predicates for non-NULL,
  non-empty cells), `insert-cell-iprefix-clause` /
  `insert-cell-isuffix-clause` (case-insensitive wildcard-escaped prefix
  `'escaped%'` and suffix `'%escaped'` `ILIKE` predicates for non-NULL,
  non-empty cells), `insert-cell-is-not-distinct-clause` /
  `insert-cell-is-distinct-clause` (NULL-safe
  `WHERE "col" IS [NOT] DISTINCT FROM ...` matching escaped literals or `NULL`),
  `insert-cell-gte-clause` / `insert-cell-lte-clause` / `insert-cell-gt-clause`
  / `insert-cell-lt-clause` (cell lower/upper bounds
  `WHERE "col" >= ...` / `<= ...` / `> ...` / `< ...`, refusing NULL cells cleanly),
  `insert-row-where-clause`, `insert-row-jsonb-literal`,
  `insert-column-array-literal`, `insert-column-any-clause`,
  `insert-column-not-any-clause`, `insert-column-unnest-cte` (deduplicated
  `WITH vals("col") AS (SELECT * FROM unnest(ARRAY[...]))` CTE),
  `insert-column-values-cte` (deduplicated `WITH vals("col") AS (VALUES ...)`
  CTE), `insert-column-between-clause` / `insert-column-not-between-clause`
  (by value when every value is a number, `Infinity` and `NaN` included, otherwise
  lexicographical `WHERE "col" [NOT] BETWEEN '<min>' AND '<max>'`),
  `insert-column-not-in-list`,
  `insert-row-update-sql`, `insert-row-delete-sql`, and
  `insert-row-upsert-sql` draft composite visible-column `WHERE` predicates,
  `'{"col":...}'::jsonb` literals, deduplicated `ARRAY[...]` /
  `= ANY(ARRAY[...])` / `<> ALL(ARRAY[...])` / `unnest(ARRAY[...])` /
  `VALUES (...)` / `NOT IN (...)` column predicates or queries, negated or ILIKE cell
  predicates, or keyed single-row `UPDATE` /
  `DELETE` / `ON CONFLICT` upsert statements as a single undo step without
  executing SQL, `insert-values-cte`
  drafts a non-executing `WITH sample (...) AS (VALUES ...) SELECT * FROM
  sample;` CTE over up to `200` visible retained rows, and
  `insert-result-column-name` / `insert-visible-column-list` paste quoted
  column names or visible projection lists (including 0-row results with
  columns) into the active editor as a single undo step (`MAX_COPY_SQL_BYTES = 1
  MiB`). `insert-filter-where-clause` compiles non-empty structured Results
  filters (refusing >16 terms, >1024 bytes, >64 unqualified columns, unknown
  columns, NUL bytes, or >1 MiB SQL) into PostgreSQL `WHERE` SQL,
  `insert-result-order-by` drafts `ORDER BY "col" ASC|DESC NULLS LAST`,
  `insert-cell-sql-literal` pastes an escaped scalar literal or `NULL` as one
  undo step without executing SQL, and `copy-column-stats` copies a bounded
  plain-text `ColumnQuickStats` summary through the opt-in OSC 52 review.

## Structured result filtering and object quick SQL

- **Structured result filtering (`result_filter`)**: Typing `/` in Results supports
  up to `16` terms (`MAX_FILTER_TERMS`) within `1024` bytes (`MAX_FILTER_LEN`),
  combining bare terms, quoted phrases, `!negation`, and column predicates
  (`col:sub`, `col:=exact`, `col:!=exact`, `col:^prefix`, `col:$suffix`,
  `col:null`, `col:!null`/`col:notnull`, `col:empty`/`col:!empty`, numeric
  `col:>N`/`>=`/`<`/`<=`/`min..max`). Unknown column names render an explicit
  warning in Results via `Theme`/`Token` and return zero rows rather than
  falling back. A filter past a limit is applied up to it, and Results says so.
  Text is compared without regard to case, also in the SQL that
  `insert-filter-where-clause` drafts. `filter-by-cell`, `exclude-by-cell`, `filter-column-null`, and
  `filter-column-not-null` apply or compose structured terms within the `16`
  term / `1024` byte cap; `clear-result-filter` and `Esc` clear an active filter
  in Results without running SQL.
- **Object-tree quick SQL builders (`object_sql`)**: When Objects has focus,
  `object-select-preview`, `object-count-rows`, `object-insert-template`,
  `object-update-template`, `object-delete-template`, `object-column-list`,
  `object-select-latest`, `object-column-distribution`,
  `object-column-distinct`, `object-table-size`, `object-table-stats`,
  `object-index-usage`, `object-column-null-check`, `object-analyze-template`,
  `object-column-duplicates`, `object-table-locks`,
  `object-table-constraints`, `object-table-triggers`, `object-table-policies`,
  `object-table-grants`, `object-table-io-stats`, `object-table-partitions`,
  `object-column-stats`, `object-table-foreign-keys`, `object-table-options`,
  `object-table-toast`, `object-column-minmax`, `object-table-indexes`,
  `object-table-vacuum-status`, `object-table-columns`,
  `object-column-length-stats`, `object-table-rules`,
  `object-table-sequences`, `object-table-dependencies`,
  `object-column-percentiles`, `object-table-publications`,
  `object-table-extended-stats`, `object-table-index-io`,
  `object-column-whitespace-check`, `object-table-inheritance`,
  `object-table-comments`, `object-table-referencing-views`,
  `object-column-case-conflicts`, `object-table-replica-identity`,
  `object-table-column-defaults`, `object-table-bloat-estimate`,
  `object-column-cardinality`, `object-table-autovacuum-thresholds`,
  `object-table-unused-indexes`, `object-table-column-grants`,
  `object-column-pattern-profile`, `object-table-freeze-age`,
  `object-table-duplicate-indexes`, `object-table-unindexed-fks`,
  `object-column-empty-vs-null`, `object-table-invalid-indexes`,
  `object-table-hot-updates`, `object-table-column-storage`,
  `object-column-non-ascii`, `object-table-not-valid-constraints`,
  `object-table-disabled-triggers`, `object-table-seq-vs-idx-scans`,
  `object-column-rare-values`, `object-table-check-constraints`,
  `object-table-dml-activity`, `object-table-column-collations`,
  `object-column-top-lengths`, `object-table-exclusion-constraints`,
  `object-table-generated-columns`, `object-table-partial-indexes`,
  `object-select-sample`, `object-column-indexes`,
  `object-table-visibility-map`, `object-column-time-buckets`,
  `object-column-prefix-distribution`, `object-vacuum-template`,
  `object-create-index-template`, and
  `object-insert-name` insert quoted SQL or `"schema"."object"` identifiers into
  the active editor as a single undo step without executing SQL
  (`DEFAULT_PREVIEW_LIMIT = 100`, capped at `200` columns `MAX_OBJECT_SQL_COLUMNS`
  and `1 MiB` `MAX_OBJECT_SQL_BYTES`, rejecting empty identifiers and embedded
  NUL bytes). `object-select-latest`, `object-column-distribution`,
  `object-column-distinct`, `object-column-null-check`,
  `object-column-duplicates`, `object-column-minmax`,
  `object-column-length-stats`, `object-column-percentiles`,
  `object-column-whitespace-check`, `object-column-case-conflicts`,
  `object-column-cardinality`, `object-column-pattern-profile`,
  `object-column-empty-vs-null`, `object-column-non-ascii`,
  `object-column-rare-values`, `object-column-top-lengths`, and
  `object-column-prefix-distribution`, `object-column-indexes`, and
  `object-column-time-buckets` operate on a
  selected column row (using its parent object), `object-table-size`,
  `object-table-stats`,
  `object-index-usage`, `object-analyze-template`, `object-table-locks`,
  `object-table-io-stats`, `object-table-options`, `object-table-toast`,
  `object-table-indexes`, `object-table-extended-stats`,
  `object-table-index-io`, `object-table-bloat-estimate`,
  `object-table-unused-indexes`, `object-table-freeze-age`,
  `object-table-duplicate-indexes`, `object-table-invalid-indexes`,
  `object-table-column-storage`, `object-select-sample`,
  `object-column-stats` (column row),
  `object-vacuum-template`, and `object-create-index-template` (63-byte
  PostgreSQL index name cap, omitting `CONCURRENTLY` on partitioned parent
  tables) operate on tables, partitioned tables, and materialized views (or
  their column rows), `object-table-constraints`, `object-table-policies`,
  `object-table-partitions`, `object-table-foreign-keys`,
  `object-table-vacuum-status`, `object-table-sequences`,
  `object-table-publications`, `object-table-inheritance`,
  `object-table-replica-identity`,
  `object-table-autovacuum-thresholds`,
  `object-table-unindexed-fks`,
  `object-table-hot-updates`,
  `object-table-not-valid-constraints`,
  `object-table-disabled-triggers`, `object-table-seq-vs-idx-scans`,
  `object-table-check-constraints`, `object-table-dml-activity`,
  `object-table-column-collations`, `object-table-exclusion-constraints`,
  `object-table-generated-columns`, and
  `object-table-partial-indexes` operate on tables
  and partitioned tables, and `object-table-triggers`, `object-table-grants`,
  `object-table-columns`, `object-table-rules`, `object-table-dependencies`,
  `object-table-comments`, `object-table-referencing-views`,
  `object-table-column-defaults`, and `object-table-column-grants` operate on
  tables, partitioned tables, foreign tables, and views (plus materialized views
  for `object-table-grants`, `object-table-columns`, `object-table-rules`,
  `object-table-dependencies`, `object-table-comments`,
  `object-table-referencing-views`, `object-table-column-defaults`, and
  `object-table-column-grants`) with single-quote string/regclass escaping. `object-collapse-all` and
  `clear-object-filter` manage Objects tree expansion and filtering offline
  without contacting PostgreSQL. `object-update-template`
  and `object-delete-template` always emit primary-key `WHERE` predicates or
  `WHERE /* add condition */ false;` so unguarded writes are never drafted,
  while `object-copy-name` copies `"schema"."object"` through the opt-in OSC 52
  value-free confirmation review.
  Generated SQL preserves exact identifier bytes, including CR and CRLF.
  Limits of the Feature 171 drafts: `object-select-sample` samples whole pages,
  so rows are clustered and a small table often returns none.
  `object-column-indexes` reports indexes, not their scan statistics, returns no
  rows for a view or foreign table, and omits indexes created on one partition
  when run on the partitioned parent; `key_position` and `is_key_column` are
  NULL when the column appears only in an index expression or predicate.
  `object-table-visibility-map` is offered for tables and materialized views
  only (a partitioned table stores no pages), and its page figures are estimates
  stored by the last `VACUUM`, `ANALYZE` or DDL. `object-column-time-buckets`
  accepts built-in `date` and `timestamp` columns (not domains or arrays), reads
  the whole table, returns the newest 100 days that have rows, leaves out
  NULL, `infinity` and `-infinity`, buckets a `date` column on the date itself,
  and cuts `timestamptz` days in the session `TimeZone`.
  Object, dependency and filtered History palette entries insert their SQL
  text exactly. Terminal paste converts CR and CRLF to LF.
  INSERT templates omit stored and virtual generated columns and
  `GENERATED ALWAYS` identity columns. `GENERATED BY DEFAULT` identity and
  ordinary defaulted columns can still take explicit values. A known column
  set made entirely of server-generated columns uses `DEFAULT VALUES`.
  The INSERT generator applies Run's `64` distinct named-parameter limit to
  writable columns. Wider templates leave the draft in place and surface
  the limit while the rest of the quick SQL actions use the catalogue bounds.

## Local history search, statistics and export

- **Offline CLI (`ignatius history`)**: `history search`, `history stats`, and
  `history export` inspect the local `history.jsonl` file strictly offline
  without contacting PostgreSQL (`MAX_HISTORY_QUERY_LIMIT = 10_000` entries per
  query). Filtering supports substring search, `--database`, `--environment`,
  `--status`, and `--since`. Credential-mentioning statements
  (`mentions_a_credential`) are omitted and targets/SQL pass through
  `redact_text` defense-in-depth. The `sql` format ends each statement with its `;`,
  and writes one that would take in the next as a comment: an open quote, comment or
  parenthesis, a backslash command, or `COPY ... FROM STDIN`.
  Writing via `--output` refuses symlinks and
  non-regular files, refuses overwriting existing files without `--force`, and
  publishes atomically (`jsonl`, `csv`, or `sql`).
- **TUI History palette (`open-history`)**: `Palette::from_history_entries` adds
  `@db:<name>`, `@env:<name>`, and `@status:<outcome>` inline filter tokens plus
  a sanitized, bounded SQL + metadata Spotlight preview pane.

## Guided discovery

Feature 015 is a presentation layer over the existing interactive model. The
first frame, empty and blocked states, contextual footer, and general command
palette derive from current focus, connection, query, result, object and history
state. The active configured keymap is the authority for every key shown; the
footer is bounded to five complete pairs and the palette can search by intent.

Discovery is not available as a plain-mode feature because plain mode already
has its own line-oriented contract. It does not add telemetry, cloud calls,
automatic queries or metadata reloads, clipboard transfers, or persisted
onboarding state. Opening, searching, rendering and dismissing discovery leave
SQL, result data, selection, connection, transaction and history unchanged.

This slice does not change CSV, TSV, JSON, NDJSON, Markdown, table, streaming
export, history, diagnostics, or terminal-restoration output. Automated rendering
and reducer evidence is separate from hand use in Warp, Windows Terminal, Linux
terminals and screen readers.

## Keyboard pane controls

The full-screen client supports session-local split adjustment with `Ctrl+K ,`
and `Ctrl+K .`, and zoom/restore with `Ctrl+K z`. Objects focus changes sidebar
width within 20-60 cells; Editor and Results focus change editor height while
preserving at least three outer rows for each main pane. The active keymap and
palette expose the same actions. See [keymap](../design/keymap.md).

Zoom fills the body while retaining header/footer. Focus moves the visible
zoomed pane; restore returns the saved split preferences exactly, with effective
rectangles clamped to the current size. Paging and completion anchoring share
the renderer's geometry. Errors and failed transactions restore the ordinary
layout outside Results focus, while Results can zoom its diagnostic/recovery
surface. Chords retain modal input ownership until their action is resolved.
At the minimum usable compact size, diagnostic text has a content row and
layout feedback preserves transaction facts without covering pane content.

Split/zoom preferences are never persisted. `[ui] density = "comfortable"`
(default) or `"compact"` selects title padding, the empty grid toolbar row,
footer hint caps (six/four) and preferred overlay clearance from one table.
Notices and the existing one-cell grid padding remain present. Unknown density
values are refused with configuration exit 3 before taking terminal modes;
there is no density CLI flag or runtime toggle. Mouse split-bar and column-edge
dragging are implemented with the same bounds as the keyboard routes (20..=60
sidebar columns, minimum 3 pane rows, 4..=64 result column cells).
Rendered-buffer checks and actual native terminal use remain separate
acceptance classes. Density itself does not change acceptance policy.

Clipboard, generated UPDATE, production-run, EXPLAIN ANALYZE and named-parameter
reviews now share scrollable content and a fixed input/command rail. Both
acceptance aliases require usable geometry and the current final page, followed
by existing typed-name/identity/posture checks. Home/End and page/move actions
stay within the review. Actual resizing resets it; acceptance that first
observes a changed backend size waits for repaint and another explicit key.
Below 40x8 or without two readable body rows, the client explains how to enlarge
or cancel and sends nothing. Late cell-update metadata cannot cover a newer
input/review owner. Feature 018 T037-T040 records implementation and acceptance.

Help keeps every active binding/chord and complete description reachable by
local scrolling, with a fixed navigation/close/palette rail. Long and Unicode
key labels wrap without colliding with descriptions. At narrow widths the rail
teaches page scrolling; first/last keys remain available. Ordinary typing/paste
cannot edit covered SQL. A cancelled palette or prefix returns to its help
position; a real command choice reveals its target, including clearing covered
reading panels before object insertion. `Space` is named visibly. Feature 015
T042 records local implementation/rendered checks; native hand use is separate.

## Long SQL lines

The editor follows the caret horizontally while its line-number/statement
gutter stays fixed. Completion anchoring and editor hit regions use the same
sanitised display-cell view, including wide and combining graphemes and complete
escaped-control representations. Source SQL, scalar cursor columns and undo
state are unchanged; there is no soft wrap or persistent scroll setting.

When text capacity is positive, an oversized or zero-width caret unit has a
selected blank fallback. Partial wide/control units at a viewport edge become
position-preserving blanks. No text capacity means no caret-visibility claim
or completion popup. This does not enable mouse dispatch. Feature025 FR-2529 /
T058 records scoped implementation and evidence; native emulator/font and
whole daily-use acceptance remain separate.

T059 bounds retained display-unit metadata to the visible window plus a caret,
while line width/scalar facts still scan the source. Sanitisation precedes the
ASCII fast path; Unicode and escaped controls retain the same mapping. Exact
styled-buffer parity and local large-line diagnostics are recorded in
[verification](../operations/verification.md#w10-long-line-renderer-diagnostic---2026-10-25).
Observed process RSS and renderer times are not memory ceilings or release p95.

## Manual themes and presentation

The manual-theme slice supports `dark`, `light`, `high-contrast` and `custom`
in `[ui] theme`. A single optional `[theme]` table inherits a built-in palette
and overrides exact named RGB tokens. The complete resolved palette is checked
even when inactive or colour is disabled. Invalid definitions refuse with
configuration exit 3 before terminal acquisition or configuration writes.
Existing ordinary configuration validation and migration behavior are retained.
See [theme tokens](../design/theme-tokens.md) for grammar and contrast scope.

The presentation layer paints surfaces across a three-level elevation ladder:
`Surface` (base canvas), `SurfacePane` (pane interior) and `SurfaceOverlay`
(dialogs, prompts, palette and completion popups). Four colour depths are
supported: `TrueColor` (24-bit direct RGB), `Indexed256` (quantized 256-colour
cube and grayscale), `Basic16` (the terminal's own foreground, red and blue) and `None`
(monochrome / modifier-only). Depth can be selected via `--color-depth` or
`[ui] color-depth`. At `Basic16` and `None`, background surfaces remain
unpainted so cells inherit the terminal's own background, with semantic meaning
carried through borders, text modifiers and words. `Basic16` is the same in every
theme and readable on black and on white. It was looked at in xterm 390 on Ubuntu
24.04 with both backgrounds, under Xvfb; a light Windows console was not.

The Session / Switch theme palette entry cycles the validated catalog without
writing files or changing connection/query state. Direct bindings preserve input
owners; palette cancellation retains covered reading positions. The choice
survives resize and profile changes for the session. Rendered-buffer evidence
includes five palettes and colour-off/depth/glyph/density combinations; native
font, DIM, emulator appearance and hand use remain separate. Automatic background
detection via OSC 11 (`ui.theme = "auto"`, `T028`, `T028b`, `T032`) probes the
terminal in raw mode with a 100 ms deadline before alternate-screen entry,
chooses `light` when relative luminance is at least 0.5 and `dark` otherwise
(including on timeout), filters late replies on the input thread, and reports
the outcome in `ignatius doctor`.
The integrated manual source passed full local verification on 25 October 2026:
1,497 harness cases, actual PostgreSQL 18.6 plain/TLS and styled-buffer review.
The local macOS socket case is skipped. Published `d92c416` in draft PR35 passed
hosted Linux/macOS/Windows, pinned/MSRV and PG14/18 plain/TLS plus a real Linux
socket. Main-targeted CodeQL subsequently passed at `354fc82`.
[CodeQL run](https://github.com/tkomane/ignatius/actions/runs/44660626847)
T057 corrects the existing ignored `[ui] color` startup/doctor route. The final
gate includes that correction; actual owned macOS PTY startup/quit probes show
configured never emitting no painted SGRs, with explicit always/NO_COLOR controls.

## Terminals

| Terminal | Status |
| --- | --- |
| macOS, in a pseudo-terminal | Verified: full-screen render, Ctrl+R executed a query, Ctrl+Q restored the terminal, with the exact escape sequences captured |
| Warp on macOS, interactive | Installed signed Warp `0.2026.11.11.08.17.01` launched the `5e5712a` archive via temporary launch configuration on 21 November 2026 (`116x30`, `WarpTerminal`). Verified OSC 11 reply (`\x1b]11;rgb:0000/1313/1919\x07`, luminance `0.005359` -> `dark`), `doctor --json` (`11 ok`), live `verify-full` PG 18.7 `--plain` journey, and full-screen `SIGTERM` restoration of `stty -g` and OSC 11 (`ui.theme = "auto"`, `NO_COLOR=1`, `--ascii`, `ui.mouse = false`). Human interactive keyboard/mouse/visual hand use and cursor appearance remain open. See [Warp acceptance](../operations/verification.md#installed-warp-acceptance-pr-121-and-adr-0008---21-november-2026) |
| Warp Integration on hosted Apple silicon | The source-built renderer displayed the `5e5712a` archive's live read-only result over `verify-full` TLS. Ctrl+Q restored the shell and PTY modes. The recovered prompt showed a cursor, and the OSC 11 response matched before and after. [Renderer evidence](../operations/verification.md#cancellation-fix-candidate---20-november-2026) |
| Live terminal resize | The macOS PTY and automated Linux xterm verified compact and minimum-size layouts, then recovered retained results |
| Windows Terminal, Windows Server 2025 x64 | The archived client restored console modes and main-screen pixels in Windows Terminal 1.25.3131.0. All 24 standalone Guard cases restored the native modes, cursor, paste state and main screen. [Packaged renderer evidence](../operations/verification.md#packaged-windows-terminal-startup-and-quit---20-november-2026) and [native Guard matrix](../operations/verification.md#native-windows-bracketed-paste-restoration---20-november-2026) |
| Windows Terminal, Windows 11 ARM64 | Native Windows Terminal 1.25.3131.0 and PowerShell 7.6.10 ran the `5e5712a` x64 archive under emulation. The workbench returned a read-only `verify-full` result against loopback PostgreSQL 17.12. Ctrl+Q restored console modes, the main-screen crop, all 171 calibrated cursor pixels and the same PowerShell prompt. PowerShell 7 hand use remains open. [Current workbench evidence](../operations/verification.md#cancellation-fix-candidate---20-november-2026) and [cursor calibration](../operations/verification.md#calibrated-windows-11-arm64-cursor-restoration---20-november-2026) |
| Linux xterm 390 | On Ubuntu 24.04.5 x86-64 under Xvfb, the automated renderer displayed PostgreSQL 18.7 query results over verified TLS and over a separate Unix socket. Both runs verified resize recovery and terminal restoration. Linux desktop hand use remains open. [Renderer evidence and resize-gravity limit](../operations/verification.md#linux-xterm-renderer-and-restoration---19-november-2026) |
| `TERM=dumb` | Use `--plain`, which is a full client with no full-screen interface. The full-screen client refuses when stdout is not a terminal (`!is_terminal`, exit 2); when attached to a real TTY with `TERM=dumb`, the `5e5712a` build forces color off (`0` SGR color sequences) rather than refusing full-screen entry |
| Not a terminal (piped) | Full-screen client refuses; `query` works normally |

Minimum size for the full layout is 80x24. Below that a single-pane layout is
used; below 40x8 a message states the current size, the minimum, and the
line-oriented alternative.

Mouse capture defaults to on (`ui.mouse = true`) in the interactive client,
enabling click-to-focus, row selection, header sorting, double-click actions,
split-bar dragging and wheel scrolling. Setting `ui.mouse = false` disables capture
so the terminal owns every pointer gesture. Holding `Shift` while dragging
preserves the terminal's native text selection even when mouse capture is active.
Bracketed paste is enabled during full-screen sessions and cleanly restored on exit,
with pasted payloads capped at 1 MiB.

On Unix, SIGTERM, SIGINT and SIGHUP from outside close the workbench even while a
key chord or modal is active. `Ctrl+C` typed in the workbench is a key and keeps its
own meaning. The signal restores the terminal and leaves interrupted drafts available in the
recovery journal when recovery is enabled. Owned macOS PTY checks of SIGTERM cover a
successful exit, restored modes and cooked input after a single signal, and
reopening a preserved draft.

Recovery status, the startup capsule and SQL export continue to identify a
missing tail when a saved recovery prefix was edited and checkpointed again.
The version 1 JSON recovery format keeps the same truncation field.

One enabled workbench owns the recovery slot per data directory. A workbench
that finds the slot in use remains editable with recovery off for that launch.
Use a separate `IGNATIUS_DATA_DIR` to give concurrent workbenches independent
recovery. Use separate directories when one executable predates slot locking.
Headless status and restore can read a checkpoint while its workbench is open.
Headless discard reports a configuration error (exit `3`) while the slot is
held. An unreadable or non-regular journal is reported at startup and left in
place for a later explicit discard.

On macOS, owned-PTY children prove error-return and caught-panic cleanup through
the actual terminal guard/hook for all mouse/paste/alternate-screen options.
The hook attempts acquired-mode restoration before previous-hook details and
reports failed cleanup truthfully. This is separate from native visual use, a
full uncaught product crash and Windows ConPTY acceptance. Crash details may
contain sensitive information and cannot prove a database write outcome.

At published `7d167a9` on 25 October 2026, the owned Windows ConPTY no-guard,
known-unrestored and acknowledged hung-child controls passed. The initial
Guard test observed raw/mouse and alternate-buffer transitions, then failed
the acquired cursor-visibility assertion. The separate `65cf237` calibration
observed native setters and main-screen VT. Its alternate-screen cursor
reading stayed constant. Matrix admission remained open at that stage.
[Initial ConPTY diagnostic](../operations/verification.md#w07-064-first-windows-capability-harness---2026-10-25)

## Themes and M12-M14 CLI subcommands

Built-in themes accept `"dark"`, `"light"`, `"high-contrast"`, `"field-industrial"`,
`"material"`, `"atelier"`, `"paper"`, or `"auto"` (with optional `[theme]` color token overrides in
config):

- `field-industrial`: dark matte slate surface palette with amber/orange signal
  tokens.
- `material`: Google Material Design 3 Tonal Dark palette with blue primary, cyan
  secondary, and sage semantic tokens meeting WCAG contrast thresholds across
  all four surface tiers.
- `atelier`: warm obsidian-espresso editorial dark palette (`#141210` / `#1B1917` /
  `#24211E` / `#2E2A26`) with terracotta focus (`#E6825C`), warm champagne
  selection (`#D8BE9A`), eucalyptus info (`#8EC5BC`), and antique gold accents,
  WCAG-verified across all four surface tiers.
- `paper`: warm archival rag-paper editorial light palette (`#EAE3D5` / `#F6F1E7` /
  `#E4DCCD` / `#DBD2C1`) with carbon ink (`#1E1B18`), Sienna focus (`#9A3115`),
  and Prussian slate selection (`#25486B`), WCAG-verified across all four surface
  tiers.

Non-interactive M12-M14 subcommands (`ignatius replication`, `cluster`, `browse`,
`plan-diff`, `analytics`, `bench`, `snapshot`, `runbook`) follow the repository
read/write safety contract:

- **Read vs write guards.** `replication`, `cluster`, `browse` reads,
  `plan-diff` (`ROLLBACK`-wrapped `EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS)`,
  which with `--analyze` refuses non-read statements against production targets
  unless `--allow-write` is passed), `analytics` (the same refusal),
  `bench` (default transaction rollback isolation unless `--no-rollback`, and
  refuses non-read statements against production targets in either rollback mode
  before credential fetch or connection unless `--allow-write` is passed),
  `snapshot capture|check`, and `runbook` (`--dry-run` or live mode without
  `--allow-writes`) refuse or isolate unintended mutations on target databases.
- **Deterministic exit gates.** Gate failures (`bench --fail-on-regression-pct`,
  `snapshot check --fail-on <breaking|warning|any|never>`, `runbook` write-guard
  refusal or `@expect-rows` mismatch) return exit code `1` (`ExitCode::Findings`)
  alongside structured `table`, `plain`, `json`, or `markdown` output.
- **`NaN` and `Infinity` in `analytics`.** The mean, the deviation and the percentiles leave
  them out, where `avg` in PostgreSQL gives `NaN` or `Infinity`. A notice says how many. In
  `plain` that number is `not_finite`, and in `json` `not_finite_count`.
- **Snapshot schemas.** `snapshot capture --schema` refuses a schema that does not exist
  with exit `2`. So does `snapshot check`, also for the schema that the baseline names,
  unless the baseline has objects in it. Those are then reported as dropped.
- **Snapshot limits.** A snapshot keeps at most 500 tables, views, sequences and
  enum types each, 5000 columns, 5000 constraints, 2000 indexes and 1000 policies.
  A comparison with a snapshot that reached a limit is incomplete: the report says
  so (`incomplete` in `plain` and `json`), and `snapshot check` exits with `1`
  unless `--fail-on never` is given. An object beyond the limit is not compared and
  can look dropped or added. For a larger database, make a baseline for each schema
  with `snapshot capture --schema` and check against that. The workbench overlay has
  no schema filter.
- **Foreign keys to a partitioned table.** PostgreSQL keeps a copy of such a key for each
  partition. A snapshot holds the key that was declared, and not the copies. A file from
  `0.1.0-rc.5` or earlier holds them too, without a mark. `snapshot check` leaves out of such
  a file each key that looks like a copy and that the database does not list. A `Note` in the
  report (`note` in `plain` and `json`) names them. Capture the file again to compare
  everything.

## Structured values, plan history and fleet health

- [Structured Cell Detail](../design/structured-type-inspector.md) reads
  retained PostgreSQL text with described type metadata. JSONB, ARRAY and
  RANGE are built-in types. Spatial and vector support uses types owned by
  the installed PostGIS and pgvector extensions. The raw view remains available
  when a structured preview or edit is unavailable. Edits require a current
  direct result, a usable primary key and a writable non-production session.
- [Query plan history](../design/query-plan-history.md) captures planner
  estimates and optional read-only benchmark and EXPLAIN metrics. The local
  catalog retains 32 series of 64 observations. Machine-readable JSON and
  offline inspect and forget operations use the same catalog.
- `ignatius fleet` compares one baseline profile and up to three candidate
  profiles. PostgreSQL catalog snapshots, extension versions and a fixed
  settings allowlist use read-only sessions. A partial or unavailable target
  stays visible in the report. Drift and incomplete evidence return exit 1.
  It does not use `PGPASSWORD` and the other variables that
  [the reference](../reference/cli.md#exit-codes) lists.

## Platforms

| Platform | Status |
| --- | --- |
| macOS on Apple silicon | Hosted tests and the source-built Warp renderer passed. Two exact archived builds replaced one another and rolled back in an isolated install path. Since 27 December 2026 the hosted tests run here only when started by hand, before a release. Signed Warp hand use remains open. |
| macOS on Intel, GitHub `macos-26-intel` runner | The tests of every pull request and every commit of `main` run here since 27 December 2026. No archive is built for it, but the one for Apple silicon is built on it. |
| Windows, GitHub `windows-latest` runner | Windows Server 2025 build/tests/startup/refusal passed. Native Windows Terminal and ConPTY restoration passed all 24 Guard cases. Windows 11 hand use remains open. |
| Linux, GitHub-hosted runners | Platform tests use `ubuntu-24.04`. PostgreSQL 14-18 and the Unix-socket contract run on `ubuntu-latest`. The archived x64 client passed automated install and rollback. Desktop hand use remains open. |
| Linux arm64, local containers | Clean `871db73` passed pinned Rust 1.97.1 library/socket/PTY checks and Rust 1.90 compilation; later CLI/export/help changes and native hand use remain open. |
| Any other architecture | Not built anywhere yet |

Historical W07 source `65cf237` separately completed three native ConPTY controls
and cursor calibration on image `win25-vs2026`/`20261021.278.1`. Its retained
sensor did not track alternate-VT visibility, so its original Guard cursor
assertion failed and its later startup smoke step did not run. The unchanged
assertion remains in the explicit-dispatch ConPTY diagnostic workflow; product
CI passing does not close native restoration acceptance.

Claims are stated by runner rather than by target triple, because the runner is
what was actually exercised. Cross-architecture builds are release work, and only
test versions are published so far. The target matrix below is
the separate packaging contract; its rows are not runtime or installation
evidence until a workflow run and the relevant platform checks are retained.

## Release target matrix

The non-publishing release workflow defines the first archive targets. A target
is not inferred from the host that verifies it, and a target outside this table
has no release artefact claim.

The published archives of `0.1.0-rc.5` are build `ci/52703208050-1`. On hosted
runners they passed the installation and rollback checks for all three targets,
and their repeat builds matched byte for byte. The published Linux archive also
passed 31 spot checks against PostgreSQL 18.7 and 14.25.
[Release](https://github.com/tkomane/ignatius/releases/tag/v0.1.0-rc.5) and
[evidence](../../release-evidence/runs/0.1.0-rc.5/52703208050-1/release-record.json).
Hand use on the three systems is still open, as the table says.

The 20 November rehearsal bound source `5e5712a` and build `ci/44721590021-1`.
Archive and executable checksums, CycloneDX inventories, repeat builds and
same-path replacement and rollback checks passed for all three targets.
The two Windows repeat builds shared a runner. Each exact archive passed a
live verified-TLS query, hostname refusal and scoped log-privacy checks.
[Candidate review](../operations/release.md#earlier-candidate---20-november-2026)
and [exact rehearsal](https://github.com/tkomane/ignatius/actions/runs/44721590021).

| Target triple | Archive format | Workflow runner | Evidence class | Current state |
| --- | --- | --- | --- | --- |
| `aarch64-apple-darwin` | `tar.gz` | Built on `macos-26-intel`, run on `macos-latest` | Hosted packaging and runtime, native archive checks | macOS 27.2.1 arm64 verified TLS, cancellation recovery, and installed Warp OSC 11/`--plain`/mode restoration against PostgreSQL 18.7. A separate hosted Warp source renderer displayed a live result and restored the shell. Human hand use in installed Warp and VoiceOver auditory review remain open |
| `x86_64-pc-windows-msvc` | `zip` | `windows-latest` | Hosted packaging, runtime and live archive checks | Windows Server 2025 x64 verified TLS against PostgreSQL 17.12. Native Windows 11 Terminal restored its cursor and console modes after running the same x64 archive under emulation. Windows Terminal hand use remains open |
| `x86_64-unknown-linux-gnu` | `tar.gz` | `ubuntu-24.04` | Hosted packaging and runtime, emulated live archive checks | Ubuntu 24.04.5 x86-64 under emulation verified TLS, consecutive cancellations and PTY restoration against PostgreSQL 18.7. The archive requires `GLIBC_2.39` symbols. Linux desktop hand use remains open |

The earlier macOS archive at `24f1c8e` failed its privacy audit when debug
logging persisted synthetic SQL. The current probes use the newer archive
and a separately verified marker. [Earlier run](https://github.com/tkomane/ignatius/actions/runs/33563497933) and
[current archive probe results](../operations/verification.md#cancellation-fix-candidate---20-november-2026).

Evidence classes have distinct meanings:

- **Automated packaging contract** means the source-controlled workflow names
  the target, builds it, records its identity, verifies its exact archive bytes
  and defines run-scoped files to upload. It does not prove that a hosted run
  succeeded, installation or hand use.
- **Hosted build only** means the target binary compiled on the named runner,
  but the archive and retained evidence steps did not complete. It is not
  packaging, installation or hand evidence.
- **Hosted packaging evidence** means the named runner completed the archive,
  record, exact-byte sidecars, blocked readiness assertion and run-scoped
  upload, and an independent download passed those packaging checks. It is not
  runtime, installation, recovery, signature, provenance or publication
  evidence.
- **CI platform evidence** means the existing CI runner built and tested the
  application on that runner. It does not prove that a release archive was
  produced for the exact target triple.
- **Hand evidence** means an operator used the client on the named platform and
  recorded the result. It is not supplied by a compile or a checksum.

Until a target has both the required packaging evidence and the applicable
installation and first-start evidence, it remains a candidate target rather
than a released support claim. Signing, provenance, publication and package
manager support are separate gates.

Unix-domain sockets are supported on Unix only; requesting one elsewhere fails
with an explanation. Owner-only file permissions are enforced on Unix; on Windows
files inherit the profile ACL and this program makes no stronger claim.

## Buffered retained-result data

Buffered Session ingestion applies one 33,554,432-byte logical occupied-data
allowance across all result sets in an execution. It charges actual native
ResultSet/name/type/row/Cell slots and UTF-8 payload before application-owned
copies. Descriptions and rows are admitted whole; the first data refusal closes
further data admission while PostgreSQL rows and CommandComplete are consumed.
Existing row caps and zero-row count-only mode remain separate. A row still
eligible for retention is refused if a cell exceeds 1 MiB. A CLI row-cap
override does not disable the 32 MiB allowance.

The driver can buffer incoming frames and queue batches before returning rows.
The allowance covers the current buffered execution and excludes driver
buffers, prior results, metadata caches, spare capacity and control vectors.
Public construction of synthetic result sets sits outside the allowance.
Streaming exports keep complete values and bypass the allowance.
[Operational resource bounds](../../specs/001-foundation-vertical-slice/contracts/operational-resource-bounds.md#incoming-driver-allocation-boundary)

An unavailable essential description is distinct from a known zero-row answer.
It retains only its typed reason, source-column count and delivered-row count.
JSON adds `data_unavailable: "retained_result_limit"` and `source_column_count`
only to that case, alongside empty columns/rows and `truncated: true`. Other
script formats emit no invented data and disclose unavailability on stderr;
NDJSON still refuses multiple result sets before writing. Available-result
encoding remains unchanged.

The TUI keeps a fixed execution-level loss summary, including later result sets,
and shows complete numeric facts or defers them until space is available. An
unavailable description refuses retained-data actions before I/O; a future
complete streaming export must be chosen before a deliberate execution. No SQL
is replayed or cancelled, and no setting or transaction state is changed because
of the client allowance. True errors, cancellation and unknown outcomes retain
their existing precedence.
