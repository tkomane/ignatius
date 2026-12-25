# Migration authoring

`ignatius migrate` is forward-only. It applies files once, records what it ran,
and refuses to guess when the files and the ledger disagree.

## File naming

A migration is named `<version>_<name>.sql`, for example
`001_create_users.sql`. The version must be numeric; files are ordered by its
numeric value, so `2_` follows `1_` and `010_` follows `9_`. Duplicate versions
are refused before anything runs. Only names that end in `.sql` are read. A file
that looks like a migration but ends otherwise, such as `001_a.SQL`, is named on
standard error.

## The runner owns the transaction

Every migration and its ledger row commit together. A file must not contain a
statement that begins or ends a transaction: `BEGIN`, `START TRANSACTION`,
`COMMIT`, `END`, `ROLLBACK`, `ABORT`, `SAVEPOINT`, `RELEASE` or
`PREPARE TRANSACTION`. The runner reads every pending file first and refuses the
whole run before it writes anything. It names the file, the statement and the
line. Only the words that open a statement count, so `ON COMMIT DROP`, a column
called `release`, a PL/pgSQL body and a `BEGIN ATOMIC` body are accepted.

After each file the runner also asks the server whether the transaction is still
the one it started. If it is not, the file is not recorded as applied and the
run stops.

If any statement in a migration fails, the whole migration rolls back and the
runner stops. Earlier migrations in the same run remain applied and ledgered;
that is the forward-only contract, and the error names them. Fix the failing file
and run again.

## Every file starts the same way

The role, `search_path` and every other setting a file changes with `SET` or
`set_config` go back to their starting values before the next file. A file that
needs a `search_path` sets its own. Temporary tables, prepared statements and
session advisory locks stay until the run ends, so do not rely on them in a later
file.

`SET TRANSACTION ISOLATION LEVEL` fails in a file, because the runner has already
sent a query in that transaction. Data for `COPY ... FROM STDIN` cannot be in a
file either; use `INSERT`, or load it with `ignatius import`.

## Checksums and drift

The ledger records the SHA-256 of the exact file bytes. Editing an applied file
makes it `drifted`; deleting it makes it `missing`. Both refuse the whole run
before the first write, including later pending migrations. Restore the exact
applied bytes, or add a new migration that makes the intended change.

Line endings are part of the bytes. Keep the checkout stable across platforms
(for example with `.gitattributes`) if a migration will be applied from more
than one machine.

## Commands

```bash
ignatius migrate status "$DATABASE_URL" --dir migrations
ignatius migrate plan "$DATABASE_URL" --dir migrations --format sql
ignatius migrate apply "$DATABASE_URL" --dir migrations --dry-run
ignatius migrate apply "$DATABASE_URL" --dir migrations --to 012
ignatius migrate apply "$DATABASE_URL" --dir migrations --allow-production
ignatius migrate verify "$DATABASE_URL" --dir migrations
```

`--dry-run` prints the pending SQL and writes nothing. `verify` exits 1 on
drift or a missing file. Production targets require `--allow-production`; a
read-only session still fails at the server.

Concurrent runners serialize on a PostgreSQL advisory lock. The ledger is read
again after the lock is acquired, so two pipelines cannot apply the same
version.

`migrate apply` sets no limit on how long a migration, or the wait for another
runner, may take. `--statement-timeout` limits both, and `--lock-timeout` limits
the wait for the other runner. Inside a migration each wait for a lock is always
limited to 5 seconds, so a migration that waits for a busy table holds up other
sessions no longer than that. Once it has its locks, it keeps them until it ends.
`Ctrl+C` rolls back the migration that is running and starts no other.

## Ledger

The table is `ignatius_schema_migrations`. The first `apply` creates it in the
first schema of the `search_path`. The runner finds it once per run and uses its
full name from then on. If a ledger exists only in a schema that the
`search_path` does not reach, every `migrate` command refuses and names that
schema: reading the ledger as empty would run applied migrations again. To keep a
separate ledger for another schema of the same database, create the table there
first.

| Column | Meaning |
| --- | --- |
| `version` | The version text from the file name, primary key |
| `name` | The name after the version prefix |
| `checksum` | Lowercase SHA-256 of the applied bytes |
| `applied_at` | Server timestamp |
| `execution_ms` | Server execution duration recorded by the runner |

The ledger is ordinary data. Back it up with the database; do not edit it by
hand. A ledger row with a non-numeric version is refused as a corrupt ledger.

## Not provided

- Down migrations or automatic rollback.
- A background scheduler.
- Inferring a baseline from an existing schema. Adopting an existing database
  requires an explicit, reviewed decision outside this tool.
