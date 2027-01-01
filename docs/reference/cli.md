# Scripting and CI

Part of the [README](../../README.md). Headless commands, exit codes and every subcommand.

The same binary runs headlessly without a terminal UI. `ignatius query` reads SQL from `-c`, `-f`, or stdin and writes `table`, `csv`, `tsv`, `json`, `ndjson`, `markdown`, or `insert`:

```bash
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json

# Named parameters come from environment variables, never CLI arguments
IGNATIUS_MONTH=2026-11 ignatius query "$DATABASE_URL" -f monthly.sql --param-env month=IGNATIUS_MONTH

# Stream large exports safely; interrupted writes leave a .partial file and exit 9
ignatius query "$DATABASE_URL" -c "SELECT * FROM audit_log" --format csv --output audit.csv
```

`maintain`, `ddl --object`, `run-routine` and `profile-routine` take `name` or `schema.name`. Text without quotes is used exactly as typed, with no case folding, and is split at the first dot. Double-quote a part whose name contains a dot, and keep the quotes from the shell:

```bash
ignatius maintain "$DATABASE_URL" analyze '"my.schema".orders'
```

A routine name can have several overloads. `run-routine` and `profile-routine` then call nothing, exit `2` and list each signature. Pass the one you mean, with its argument types:

```bash
ignatius run-routine "$DATABASE_URL" 'billing.close(integer, text)' -a 7 -a final
```

PostgreSQL reads the types, as `regprocedure` does, so `int` and `timestamptz` work, and only input parameters count. The name before the parenthesis is read as above. If the same text is also the whole name of another routine, it is refused until you quote the name: `'billing."close"(integer)'` or `'billing."close(integer)"'`.

`run-routine` takes each argument as `-a name=value`, or as `-a value` by position. PostgreSQL reads the value as the parameter's type, exactly as given after outer spaces are removed. `null` in any case means `NULL`. To pass the text `null`, or to keep outer spaces, give one whole SQL string: `-a "note='null'"`. A `VARIADIC` parameter takes the whole array, such as `-a "tags={a,b}"`.

A parameter name is used exactly as typed, or in double quotes as in SQL: `-a "my arg=5"` and `-a '"my arg"=5'` are the same. A parameter without a name is listed as `arg1`, `arg2` and so on, by its place among all the parameters. A parameter of a polymorphic type such as `anyelement` takes its type from the value, and a value given here has none, so the call is refused with exit `2` unless another parameter's default settles the type.

An argument that no parameter takes is refused with exit `2` before the routine is called, and the message lists the arguments the routine does take. That covers:

- a name the routine does not have, or has in another case: `-a myarg=5` does not reach a parameter declared `"MyArg"`
- a position past the last input parameter
- an `OUT` parameter or a column of a `RETURNS TABLE`, which take no value
- a second value for one parameter, whether by name or by position. A position counts every `-a` before it, so in `-a b=1 -a 5` the `5` is for the second parameter, not the first.

A value that contains `=` needs the parameter's name or position in front of it, as in `-a "filter=a=b"` or `-a '$1=a=b'`. Without one, the text before the first `=` is read as a name.

A signature chooses the routine, but PostgreSQL still picks what the SQL runs. If it would run another overload, such as `f(text)` for `f(anycompatible)`, `run-routine` calls nothing, exits `2` and names the other one. `profile-routine` reports the same reason for its sample call. Write such a call in SQL with a typed value, such as `5::integer`. The [compatibility notes](../support/compatibility.md) say how the server is asked.

The tables of `run-routine` and `profile-routine` escape control characters in what the server sends, on the terminal and in an `--output` file alike: a line break in a value shows as `\n`. Use `--format json` for the exact values.

A notice has its `Detail:` and `Hint:` on the lines under it. The JSON also has its `context`, which is where the routine raised it.

Behind a proxy that pools by transaction, `query` warns on stderr when the SQL left something, such as a setting, for the proxy's other clients. With `--format json` the warning is `shared_session_warning`. The exit code does not change ([connection poolers](../support/compatibility.md#connection-poolers)).

`ddl`, `diff`, `mask-rules`, `partition plan` and `seed` write SQL that has to stay exact, so they cannot escape a name. When their output holds hidden control or bidirectional characters, in any format, they refuse to show it on a terminal and stop with exit code `2`. Send it to a file or a pipe to get it exactly. `partition plan` reads up to 5000 partitions of the table that you name, and refuses a table with more, because the plan could miss one.

In the rows it returns, `NULL` is `[null]` in the table and `null` in JSON. An empty text is empty in the table and `""` in JSON. A text that is itself `[null]` looks like `NULL` in the table, so use JSON when a script must tell them apart.

`profile-routine` also calls the routine once, rolled back. It takes values for that call with `-a`, as `run-routine` does, and uses the default or NULL for each parameter without one. An argument that the routine does not take ends the command with exit `2`. The report shows the call with its values. A function that returns `trigger` or `event_trigger` is not called, because PostgreSQL only runs one from a trigger. The report says what became of the call. In JSON, exactly one of three fields is not `null`:

| Sample call | Table | JSON |
| --- | --- | --- |
| Worked | `Execution Elapsed:` and the time | `elapsed_ms` is the time |
| Failed | `Sample call: FAILED`, then the reason | `sample_call_error` holds the `message` and `sqlstate` |
| Not made | `Sample call: NOT MADE`, then the reason | `sample_call_skipped` is the reason |

When the call was not made, the table has no `Rollback` and no `Invocation SQL`. In JSON, `rolled_back` is then `false`, because there was nothing to roll back, and `invocation_sql` is `null`. The exit status is `0` in all three cases, because the rest of the report stands.

Its findings come from the `plpgsql_check` extension when the database has it, and otherwise from built-in checks of the source text. The built-in checks also stand in when the extension finds nothing or cannot check the routine. The report says which one you are reading:

| | Table | JSON |
| --- | --- | --- |
| The extension's findings | `Profiler: plpgsql_check` | `analyzer` is `plpgsql_check` |
| It found nothing | `Profiler: builtin static analyzer`, then `plpgsql_check ran and found nothing.` | `analyzer` is `builtin`, `has_plpgsql_check` is `true` |
| It failed | `Profiler: builtin static analyzer`, then `plpgsql_check failed:` and the reason | the same, and `plpgsql_check_error` holds the `message` and `sqlstate` |
| Not installed | `Profiler: builtin static analyzer` | `analyzer` is `builtin`, `has_plpgsql_check` is `false` |

The extension can be installed in any schema. A finding also shows its `Detail` and `Hint` when it gives them. It refuses a routine in another language.

A table trigger function is checked against each table whose trigger uses it, because the same code can be right for one table and wrong for another. A finding names the tables and triggers it came from, in JSON as `tables`. When several tables have the same finding it is shown once, with the first five tables and a count of the rest; JSON lists them all. A trigger on a partitioned table is checked once, not again for each partition.

- When no trigger uses the function there is no table, so the extension refuses it and the report says so. To check it anyway, name a table in a comment inside the function: `@plpgsql_check_options: relid = schema.table`.
- That comment also wins over the function's triggers. Its findings name no table, because the comment does.
- The extension does not know which event runs which branch. A function that reads the old rows only for `UPDATE` still gets an error for its `INSERT` trigger, which has none. The finding names that trigger.
- An event trigger function has no table and is checked without one.

Against a production-classified target, `ignatius query`, `export`, `analytics`, `bench` and `plan-diff --analyze` refuse any non-read statement unless `--allow-write` is passed, and so does `profile-queries --reset`. In `query`, `export`, `analytics` and `plan-diff`, `--read-only` also lets a single data statement run, and the server refuses the write. `ignatius import`, `ignatius restore`, `ignatius profile-routine` and `ignatius runbook --allow-writes` need `--confirm-production` there.

`ignatius import` takes the first line of a CSV or TSV file as its header, unless you pass `--no-header`. When every name in it is exactly a column of the table, each field goes to the column that it names, in any order, and a column that is not in the header gets its default. Otherwise the fields are loaded in the order of the table, and stderr says so. That is refused with exit `2` when the number of names does not fit the table, or when a name belongs to another column than the one at its place. [Compatibility](../support/compatibility.md#bulk-import-transactions) has the details.

`browse` ends with a `next_cursor` line that holds the flags for the next page, such as `--after=42`. Add them to the same command: bash and zsh read them back exactly, also when the key holds quotes, commas or line breaks. For a script, `--format json` has the values.

`browse --after` takes each cursor value as its own `--after` flag, or a composite key joined with commas. For a single-column key, a single `--after` keeps commas inside the value; repeat `--after` when a value in a composite key holds a comma. For a table with inheritance children, pass the key, `tableoid` and `ctid` (either one `--after` per value, or joined with `,tableoid,(block,item)` at the end).

`ignatius restore` is not one transaction: after an error the database may hold a part of the archive. `--create` restores into the database named in the archive, not into the target. [Compatibility](../support/compatibility.md#backup-and-restore) has the details, with the TLS policy that `pg_dump` and `pg_restore` get.

## Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | A check found a policy threshold violation (`lint --fail-on`, `snapshot check --fail-on`, `growth --fail-on`, `bench`, or `fleet` drift), or `snapshot check` could not compare everything because a snapshot reached its limit |
| `2` | Usage error or guard refusal |
| `3` | Configuration error |
| `4` | Could not reach the server |
| `5` | Reached the server; credentials rejected |
| `6` | TLS failed under the requested policy |
| `7` | PostgreSQL reported an error for a statement |
| `8` | Cancelled |
| `9` | Export interrupted; a `.partial` file may remain |
| `70` | Internal error |

Descriptions match each command's `--help`.

Piped into plain mode (`ignatius --plain connect`), a script runs to its end as at a prompt: a failed statement, a write that production safeguards turned away and a transaction left open are said on stderr, and the exit code is still `0`. It is `4` when the connection was lost, `7` when the input ended inside an unclosed quote or comment, and `70` when the input could not be read. To stop at an error, use `ignatius query`.

`fleet` does not use `PGPASSWORD`, `PGSERVICE`, `PGSERVICEFILE`, `PGSSLMODE`, `PGTARGETSESSIONATTRS`, `PGSSLCERT` or `PGSSLKEY`, because one value would go to every server it compares. Give each profile its own settings, and its password in the password file (`PGPASSFILE`) or through an identity provider. A profile that only `PGPASSWORD` can open is reported as `unavailable` with `authentication`.

When the program that reads the output stops early, as in `ignatius sync ... | head -1`, the command still does all its work and ends with the exit code of that work. The same holds for its messages, as with `2>&1 | head -1`. Only `listen` stops then, with `0`, because its work is what it prints. Output that fails for another reason, such as a full disk, ends with `70`.

`Ctrl+C` during `maintain` or `run-routine` cancels the command on the server and exits `8` once PostgreSQL confirms that it stopped. If the request cannot be delivered, or you press `Ctrl+C` again before PostgreSQL confirms, the exit code is `4` and the command may still be running. `import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse` and `plan-diff` do the same, and send no further statement. [Compatibility](../support/compatibility.md#connection-parameters) lists which commands limit how long a statement may take.

`Ctrl+C` during `sync` does the same on the source and the destination, and rolls the destination back. Once the commit was sent it can no longer be cancelled: `sync` waits for the answer, and a second `Ctrl+C` exits `4` with the outcome unknown.

`sync` copies only between tables with the same columns and types, and `--table` stands for exactly one table, as `name` or `schema.name`. It refuses before it writes if a trigger on the destination would run, unless you pass `--allow-triggers`, or if row-level security would hide rows. [Compatibility](../support/compatibility.md#binary-sync-transactions-and-diagnostics) has the details.

`Ctrl+C` during `restore-drill` drops the scratch database that the drill created, unless `--keep` was given, and exits `8`.

`listen` writes each notification as it arrives: exit `0` after the whole `--timeout`, `8` after `Ctrl+C`, `4` if the connection was lost, when notifications may be missing, and `9` if some were dropped because the output was read too slowly.

`export` prints as it receives. In a pipe, check its exit code: after a failure, what was printed is only a part.

```bash
# Setup, configuration, history, snippets, saved queries, and offline result diffs
ignatius doctor
ignatius config validate
ignatius connect --check @production-orders
ignatius history list
ignatius history search "invoices" --database billing --status failed --since 2026-10-01
ignatius history stats --json
ignatius history export --format csv --output history.csv
ignatius history clear --yes
ignatius snippet list
ignatius snippet show cache-hit-ratio
ignatius snippet add month-end --file month-end.sql   # --force replaces your own of that name
ignatius queries list --collection billing --tag finance
ignatius queries show billing/monthly-revenue
ignatius result-diff baseline.json current.json --key order_id
ignatius completion zsh > ~/.zfunc/_ignatius

# Catalogue meta-commands such as \dt also work with -c
ignatius query "$DATABASE_URL" -c '\dt' --format json

# Lint SQL offline, apply versioned migrations, generate a data dictionary
ignatius lint migrations/ --fail-on error --format sarif --output lint.sarif
ignatius migrate status "$DATABASE_URL" --dir migrations
ignatius migrate apply "$DATABASE_URL" --dir migrations --dry-run
ignatius docs "$DATABASE_URL" --schema public --format markdown --output docs/data-dictionary.md

# Table growth, partition plans, and restore drills into a scratch database
ignatius growth "$DATABASE_URL" --top 20 --fail-on critical
ignatius partition status "$DATABASE_URL" --schema billing
ignatius partition plan "$DATABASE_URL" --table billing.invoices --period monthly --start 2026-12-01 --count 3
ignatius restore-drill "$DATABASE_URL" --backup /backups/orders.dump --dry-run

# ER diagrams, DDL, streaming COPY, pg_dump and pg_restore, schema diffs
ignatius diagram "$DATABASE_URL" --schema public --format mermaid --output schema.mmd
ignatius ddl "$DATABASE_URL" --schema public --output schema.sql
ignatius import "$DATABASE_URL" --table orders --file orders.csv --dry-run
ignatius export "$DATABASE_URL" "SELECT * FROM orders" --format csv --output orders.csv
ignatius backup "$DATABASE_URL" --output orders.dump --format custom
ignatius restore "$DATABASE_URL" --input orders.dump --dry-run
# The script changes the source schema (public) into the shape of the target schema (reporting)
ignatius diff "$DATABASE_URL" --source-schema public --target-schema reporting

# Server activity and locks, roles and RLS, routines, LISTEN and NOTIFY, maintenance
ignatius activity "$DATABASE_URL" --locks
ignatius audit "$DATABASE_URL" --section rls --schema public
ignatius run-routine "$DATABASE_URL" process_order -a 42 --rollback true
ignatius profile-routine "$DATABASE_URL" calculate_tax -a amount=100 --format json
ignatius listen "$DATABASE_URL" order_events --timeout 30 --format jsonl
ignatius notify "$DATABASE_URL" order_events "order 1042 placed"
ignatius maintain "$DATABASE_URL" vacuum orders --analyze

# Statement statistics, indexes and bloat, WAL and checkpoints, connection pools
ignatius profile-queries "$DATABASE_URL" --sort mean --limit 20 --format table
ignatius index-advisor "$DATABASE_URL" --format table
ignatius wal-stats "$DATABASE_URL" --format table
ignatius pool-stats "$DATABASE_URL" --format table

# Masking rules, cross-database copy, synthetic fixtures, replication and server settings
ignatius mask-rules "$DATABASE_URL" --schema public
ignatius sync --source "$STAGING_URL" --target "$DEV_URL" --dry-run
ignatius seed "$DATABASE_URL" --schema public --rows 25 --format sql
ignatius replication "$DATABASE_URL" --section all --format table
ignatius cluster "$DATABASE_URL" --section settings --modified-only --format json

# Keyset browsing, plan diffs, result analytics, benchmarks, snapshots, runbooks, fleets
ignatius browse "$DATABASE_URL" --table public.orders --page-size 50 --format table
ignatius plan-diff "$DATABASE_URL" --baseline "SELECT * FROM orders" --candidate "SELECT order_id FROM orders WHERE order_id = 1" --analyze
ignatius analytics "$DATABASE_URL" -c "SELECT * FROM orders" --format parquet -o orders.parquet
ignatius bench "$DATABASE_URL" -c "SELECT * FROM public.orders" --warmup 2 --runs 10 --format table
ignatius snapshot capture "$DATABASE_URL" --schema public -o schema.snapshot.json
ignatius snapshot check "$DATABASE_URL" --against schema.snapshot.json --schema public --fail-on breaking
ignatius runbook --file incident.md --dry-run --format table
ignatius plan-history show --series orders-plan --format json
ignatius fleet --baseline @app-dev --candidate @app-staging --schema public --format json
```

