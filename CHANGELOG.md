# Changelog

The single source of release notes. Every stable or preview version maps to
exactly one entry here, and a rebuild never creates a new version.

Format: `New`, `Improved`, `Fixed`, `Security`, `Known limitations`, so the same
source can generate user-facing notes.

## Unreleased

- Improved: The release and compatibility pages name `0.1.0-rc.6` as the published test version. The evidence of its build is kept in `release-evidence/runs/0.1.0-rc.6/`, byte for byte as published.

## [0.1.0-rc.6]

2 January 2027. A test version that replaces 0.1.0-rc.5: read its [release notes](release-notes/0.1.0-rc.6.md) first. In 0.1.0-rc.5, `import` loaded a file whose columns stand in another order than the table's into the wrong ones, and a snapshot of a misspelled schema made a check that never failed.

- Fixed: `ignatius import --table schema.name` loads into that schema, also with quoted names. It looked for a table of `public` with that whole name, and failed without a reason when there was none. **For a script:** a table whose own name holds a dot needs double quotes, `--table '"a.b"'`, and `--schema` with another schema in `--table` is refused with exit `2`.
- Fixed: `ignatius browse --after` accepts a text key that holds a comma, when the table has one key column.
- Changed: `ignatius browse --after` refuses a composite key that is given partly joined and partly apart, such as `--after 1,2 --after 2`, with exit `2`. 0.1.0-rc.5 took it. Join all the values with commas, or give each one its own `--after`.
- Fixed: Plain mode sends the last statement of a pipe also without `;`. It dropped it and ended with `0`. An unclosed quote or comment at the end gives exit `7`.
- Fixed: Plain mode ends with exit code `70` after a fault in the part that reads its input. It ended with `0`.
- New: The connection picker (`Ctrl+K n`) starts with "Connect again as started". It uses the address and every flag that Ignatius was started with again, for example after a lost connection, and is there without any profile too. A password that you typed is not kept, so it is asked for again.
- New: The import screen takes the path of a file with `f`. It opened only a file named after the table, in the folder where you started Ignatius.
- New: The Pub/Sub screen takes the name of a channel with `t`. It used only `events`.
- Fixed: "UPDATE statement" and "DELETE statement" for a result row put the whole primary key of the table in the `WHERE`, whichever column you selected. Where the table has none or the result lacks a part of it, they use the selected column, and a comment above the statement says that it may match several rows.
- Fixed: A statement that you draft from a result starts on a line of its own, after the statement that the cursor is in. That one gets the `;` that it lacks.
- Fixed: The filter of the object tree also finds objects in the groups that you have not opened. It reads up to 50 groups with up to 10,000 objects. Beyond that it says how many groups it did not look in, and no longer that no object matches. The next filter goes on with those, and then reads again the ones read longest ago.
- Fixed: When only the second connection, which reads the object tree, ends, Ignatius opens a new one. Until then, and when that fails, screens such as Server activity read on the connection of your queries, and the header says so if there is room.
- Fixed: When a server or network goes silent, an idle connection ends after about three minutes and the workbench says "Connection lost". It could go on saying "Ready" for hours. A command that waits for an answer from such a server ends after about three minutes too. It waited for about two hours.
- Fixed: A click in the empty space after the last column of the results selects the row.
- Improved: With an open transaction, the connection picker says that connecting rolls it back, also to the same server.
- Fixed: `Ctrl+Q` and closing a tab count a draft that generated SQL replaced, also when that SQL has run or was saved. The draft was then left in undo alone, and quitting dropped it without a word. The question says that undo brings it back.
- Fixed: `ignatius import` loads a CSV or TSV file by the names in its header when every name is exactly a column of the table. A file with the columns in another order was loaded into the wrong ones with exit `0`. A column that is not in the header gets its default. Other names are not used, and stderr says so. **A script can now get exit `2`**, before anything is sent, when the number of names does not fit the table, or when a name belongs to another column than the one at its place. `--no-header` always loads in the order of the table. [Details](docs/support/compatibility.md#bulk-import-transactions)
- Fixed: A byte order mark before the first column name no longer makes an import fail on the import screen, and a blank first line is the header there too, as `COPY` takes it.
- Fixed: An import into a table or column that does not exist says which one. It said only `COPY import failed`.
- Fixed: `ignatius snapshot capture` and `snapshot check` refuse a schema that does not exist with exit `2`. A misspelled name gave an empty snapshot, and a check against it could never fail. A schema that the baseline has objects in and that was dropped since is still drift.
- Changed: The `next_cursor` and `prev_cursor` lines of `ignatius browse` hold the flags for that page, such as `--after=42`, quoted for bash and zsh. They held `id=42`, which paged from the wrong place when it was pasted after `--after` for a text key. JSON is unchanged.
- Fixed: When piped input of plain mode ends inside an unclosed quote or comment, the message says from which line on nothing was sent, and how many complete statements that includes.
- Fixed: Piped plain mode ends with exit code `4` when it lost its connection, and sends nothing more. It ended with `0`.
- Improved: Plain mode no longer reads a long statement again for each line that has no semicolon and stands in no open quote or comment. An `INSERT` over 20000 lines took seconds to read.
- Fixed: A directory in place of the file for `snapshot check --against` or `runbook --file` is a usage error, exit `2`. It was reported as an internal error, exit `70`.
- Fixed: `ignatius docs` with an unknown schema no longer names a command that does not exist.
- Documentation: The reference lists the exit codes of plain mode, and the variables such as `PGPASSWORD` that `fleet` does not use.
- Fixed: `ignatius seed --insert` fills ordinary tables whose primary key is text or a `uuid`, with unique emails, codes, numbers or dates, with a unique index on `lower(email)` or a unique generated column, and with a unique constraint on foreign keys beside the primary key. Two rows could get the same value there, and PostgreSQL refused the whole run. A row that repeats a key now takes another value, as short as the column asks. The same command can run again with the same `--seed`, because `seed` looks for the new keys in the tables first. When nothing is left, such as for a unique enum, a notice says which table gets fewer rows or which column stays empty.
- Fixed: The screen of the test data generator in the workbench shows the notices that `ignatius seed` prints, such as a table that gets fewer rows. Its preview shows the table that you selected. It started at the first one.
- Fixed: `ignatius snapshot check --schema` compares that schema alone with a file of the whole database. It called everything in the other schemas dropped. A file that holds only another schema is refused with exit `2`.
- Fixed: `ignatius snapshot check` says `INCOMPLETE`, and not `DRIFT DETECTED`, when one snapshot reached its limit and nothing that was compared differs. The exit code stays `1`.
- Fixed: `ignatius snapshot` holds a foreign key to a partitioned table once, as it was declared. It also held PostgreSQL's copy for each partition, so a new partition looked like a new key and a dropped one like a lost key. With a file from 0.1.0-rc.5 or earlier, `snapshot check` leaves those copies out, and a note names them.
- Fixed: `ignatius diagram` marks a column as unique (`UQ`) or as primary key only when it is one. It also marked columns that an index only includes, and each of several columns that are unique together. A foreign key that holds a unique column is drawn as one to one.
- Fixed: `ignatius docs --format mermaid` draws a foreign key that is unique as one row at most. It drew every one as many.
- Fixed: `ignatius ddl` keeps `ON ONLY` for an index on a partitioned table that lacks an index on some partition, and the script of the schema writes the indexes that are attached to it. It wrote an ordinary index, which also makes the missing ones.
- Fixed: `ignatius analytics` and its screen say how many `NaN` and `Infinity` values the mean, the deviation and the percentiles leave out.
- Fixed: The tables of `browse`, `analytics`, `plan`, `diagram`, the reports and the lists line up with wide characters such as Japanese, in the command and in the workbench.
- Fixed: A command whose reader stops early, as in `ignatius sync ... | head -1`, ends with the exit code of its work. `sync`, `import`, `maintain`, `seed --insert`, `migrate apply`, `notify`, `run-routine`, `profile-routine` and `history export` ended with `70` although their work was done. It also holds for `2>&1 | head -1`, where `backup`, `runbook` and every `--output` ended with `70` too. Only `listen` still stops when its reader does, with `0`.
- Fixed: `ignatius query ... | head -1` ended with `0` when a statement failed and the reader had stopped before. It now ends with `7` and says why, as without a pipe.
- Security: With `--read-only`, a read-only profile, or `default_transaction_read_only` on, Ignatius refuses `VACUUM`, `ANALYZE`, `REINDEX`, `CLUSTER`, `CHECKPOINT`, `ALTER SYSTEM`, `COMMIT PREPARED` and `ROLLBACK PREPARED` in `query`, `runbook`, `bench`, plain mode and the editor. PostgreSQL carries them out there. **A script that relies on this** gets exit `2` from `query`, and a failed cell in `runbook`. A script that switches read-only off itself can run them. [What read-only does not stop](docs/support/compatibility.md#what-read-only-does-not-stop)
- Fixed: `ignatius audit` and the security screen show grants on single columns, grants on materialized views, and `MAINTAIN` from PostgreSQL 17 on. A column grant reads `SELECT (email, phone)`, in JSON too.
- Fixed: `ignatius index-advisor` no longer calls an index unused when a foreign key would be left without one.
- Fixed: `audit`, `diagram`, `growth` and `partition` refuse `--schema information_schema` and names that begin with `pg_`, with exit `2`. They gave an empty report with exit `0`, because they do not cover PostgreSQL's own schemas.
- Fixed: The message about an unknown `theme` names all nine, and the one about `extends` all seven.
- Fixed: Box drawing follows the first of `LC_ALL`, `LC_CTYPE` and `LANG` that is not empty. With `LC_ALL=C` and a UTF-8 `LANG` it was still used.
- Fixed: The password in a `.pgpass` line ends at a colon without a backslash, and a single backslash at its end is kept, as in `psql`. **A password with a bare colon** now needs `\:` in that file.
- Fixed: An empty `PGCONNECT_TIMEOUT` is refused with exit `3`, as `psql` refuses it. It counted as not set.
- Fixed: On Windows, `auth = "entra"` also works when the Azure CLI came from Microsoft's ZIP package or from `pip`, including a virtual environment and `pip install --user`. Before, it was found only from Microsoft's installer. The first one on `PATH` is used. As for `gcloud`, its Python starts directly and no batch file runs. No real ZIP or `pip` installation was started on Windows yet.
- Improved: When `az` cannot be found on Windows, the message says which files were looked for. An `az.cmd` or `az.bat` without its Python, such as a package manager's own launcher, is named instead of being called not installed.

## [0.1.0-rc.5]

30 December 2026. A test version that replaces 0.1.0-rc.3: read its [release notes](release-notes/0.1.0-rc.5.md) first. It also holds everything under 0.1.0-rc.4 below, which was never published.

- Fixed: `ignatius seed` fills a table whose primary key is, or holds, a foreign key of several columns, such as a note for each order line. In 0.1.0-rc.4 two rows could get the same parent. When that repeated the primary key, PostgreSQL refused all rows of the run. It is also faster with many rows.
- Fixed: `Ctrl+Q` no longer drops a draft without a word. While a tab holds changed SQL, or a note beside it, that was neither saved nor run, the first quit stays and says how many drafts there are. A second quit leaves. With nothing to lose, one quit leaves at once, as before.
- Fixed: The object tree names procedures, aggregates and window functions as such beside their names. They were listed as functions.
- Improved: While the names for completion are read again, the list still says that the snapshot it uses is partial.
- Improved: The header of the plan explorer takes one row instead of three where there is room for the details, so two more rows of the plan are visible. It names the hotspot first. In a narrow pane it leaves out whole facts and never cuts a number, and a plan that was cut says so.
- Fixed: On macOS and Linux, the workbench ends when its terminal is gone, also when it was started by a program that ignores the hangup signal. It could run on without a screen and use a whole processor core. Your drafts are kept for recovery.
- Fixed: While the workbench asks for a password, the header and the footer say `Waiting for password`. They said `Connection failed`, which they now say only when you press `Esc` or the attempt fails.
- Fixed: The header shows the classification from the flags or the profile, such as `[PROD]`, before the server answers. It showed `[UNCLASSIFIED]` until the connection was open. While a profile is still being resolved and nothing is known, it shows none.
- Fixed: The results sort an `interval` column by value in all four `IntervalStyle` settings. With `postgres_verbose` and `sql_standard` they sorted it as text. The smallest and largest value of such a column in `ignatius analytics` are right too, and `infinity` counts as the largest.
- Fixed: `ignatius completion` no longer crashes with exit `101` when its reader stops early, as in `ignatius completion bash | head -1`, or when the disk is full. Commands that print one whole answer, such as `version`, `config`, `doctor`, `lint`, `ddl`, `docs`, `audit` and `seed` without `--insert`, ended with exit `70` there. They now end quietly with the exit code of their answer, so `lint --fail-on` still reports a finding.
- Fixed: When the connection ends, the header and the footer say so on every screen, and also while nothing runs. After a routine call, a benchmark or a read for a screen they went on showing the target as connected, with `Ready` and `Autocommit`.
- Fixed: When the connection closes during a routine call, the message says that its changes were not kept, or that this is unknown when the call could commit by itself. It said that the rollback could not be confirmed, also with rollback off.
- Fixed: `Ctrl+Q` does not ask about a draft whose text is the same again as when you opened or saved it.
- Fixed: `Ctrl+Q` right after the name of a query to save leaves once the file is written. The client stayed open. If the file cannot be written, the client stays and says why.
- Fixed: `Ctrl+K -` asks before it closes a tab with a draft that was neither saved nor run, and so does closing the other tabs. The same command again closes them. Any other key takes the question back. A copy of a draft counts as a draft too.
- Fixed: `ignatius seed` fills tables with several foreign keys that share a column, such as a membership whose user and group have the same tenant. It takes parent rows that agree. Two keys on the same columns, a key to the same row or table, and a deferred cycle work too. In 0.1.0-rc.4 `--insert` refused all of these, although 0.1.0-rc.3 filled some of them. When fewer combinations of parents exist than rows were asked for, a notice says how many rows the table gets.
- Fixed: `ignatius seed --insert --table` fills a table again whose parent is left out, when the parent already holds the values. A foreign key of several columns with a generated column among them, which both tables compute alike, is filled again as well. `--rows 0` ends with exit code `0` for every kind of foreign key.
- Fixed: `ignatius docs` lists a foreign key to a partitioned table once, as it was declared. It listed every partition as a target too, so 365 partitions gave 732 arrows in the diagram. The same holds for `ignatius diagram`, for the dependencies of a table, and for the queries on constraints and foreign keys that the workbench drafts.
- Improved: Moving in a large result no longer slows down with the number of rows. With 10,000 rows, sorted and filtered, a screen update took 35 ms in a release build and now takes about 0.1 ms.
- Improved: Moving in a long SQL buffer no longer slows down with its length. With 10,000 lines, a screen update took 6.4 ms in a release build and now takes about 0.1 ms.
- Fixed: `ignatius seed` fills an ordinary join table such as `user_roles (user_id, role_id)` with every `--seed`. About one in three gave the same pair twice, and PostgreSQL refused all rows of the run. A table that shares the primary key of its parent, which nearly always failed from five rows on, gets one row for each parent. When no combination of parents is left, a notice says how many rows the table gets.
- Fixed: `--environment` and `--read-only` keep applying when you choose the same profile again in the connection picker. The workbench went on as `[UNCLASSIFIED]`, without the questions it asks on production, and could write. Another profile still uses its own settings.

## [0.1.0-rc.4]

29 December 2026. Tagged and built, but never published: `seed --insert` failed on a table whose whole primary key is a foreign key of several columns, which 0.1.0-rc.3 filled. Use 0.1.0-rc.5, which holds all of this too. The [release notes](release-notes/0.1.0-rc.4.md) are kept as they were tagged.

- Fixed: The maintenance runner says that the session is read-only and starts nothing there.
- Fixed: When the connection was lost while the maintenance runner worked, that screen could stay "running" after a reconnect. A new connection now closes the screens that belonged to the old one and ignores late answers from it. Your SQL drafts stay.
- Improved: Saving the history, recovery copies, exports, saved queries and snippets no longer holds up typing. A quit waits until the files that you asked for are written, and up to two seconds for the history. When such a file fails after the quit, the message is on stderr.
- Security: `ignatius runbook --allow-writes` ran write, DDL and destructive cells on a production-classified target without asking. It now also needs `--confirm-production`, and is refused before it connects. **A script that relies on this** gets exit `2` until it passes the flag.
- Security: `ignatius profile-routine` needs `--confirm-production` on a production-classified target, because it calls the routine once, and rollback does not undo everything. **Scripts need the flag too.**
- Fixed: `ignatius maintain` and the maintenance runner refuse `VACUUM`, `ANALYZE`, `REINDEX` and `CLUSTER` on a read-only connection. PostgreSQL itself runs them there. `maintain progress` still works.
- Fixed: The timeout of a routine call was shown but not used. `profile-routine` now ends its sample call after 10 seconds, or sooner when your own limit is lower. In the routine runner a call ends after 30 seconds, except a procedure with rollback off, and the message says that its changes were not kept. `run-routine` keeps the timeouts of your session.
- Security: Control characters in a database, user, channel or migration name, and in an unknown plain-mode command, are escaped before they reach the terminal.
- Fixed: The footer showed `Ready` and `Autocommit` while there was no connection. It now says `Connecting`, `Disconnected` or `Connection failed`.
- Improved: Reviews break lines between words, and their keys look like the keys elsewhere.
- Improved: First-run setup says everywhere that `Esc` writes the defaults, and no longer lists the keys of its last step twice.
- Improved: The selected row of the object tree stays visible when another pane has the focus.
- Improved: The error marker in the editor stands apart from the SQL, the buffer tabs are quieter, and the completion list says in fewer words when its names were read.
- Fixed: The summary line under a column cut numbers in the middle, such as `sum 5...`. It now leaves out whole values from the end.
- Improved: Sorting and filtering a large result and scrolling a large object tree take less work.
- Improved: Row numbers with several digits and error messages have space at the left.
- Fixed: `partition`, `growth`, `diagram` and `audit` match a schema name exactly. With `App` and `app` in one database they mixed the two. **A script that writes the name in another case**, such as `--schema PUBLIC`, now gets exit `2`.
- Fixed: These four commands refuse a schema that does not exist. They gave an empty report with exit `0`, so a check in CI passed without checking anything.
- Fixed: `diagram` no longer draws a one-to-one relation from an invalid unique index, and does not mark a column as unique for a partial one.
- Fixed: `docs` keeps every foreign key of a column that has several, reads quoted names with a dot, and removes characters that reverse the reading direction from Markdown and Mermaid. `references` in its JSON then lists the targets with a comma between them, and quotes a name that needs it.
- Fixed: `wal-stats`, `pool-stats` and `cluster` say when they show only the first databases, pools, waiting clients or foreign servers. Their JSON has `truncated_databases`, `truncated_pools`, `truncated_waiting_clients` and `truncated_foreign_servers`, and the screens show `50+`.
- Improved: Completion reads at most 25,000 relations and functions together, relations first, and 100,000 columns. The workbench and plain mode say so when the database has more.
- Fixed: When a background task of the workbench failed inside, the screen stayed at "Running" for good. The client now says that the task stopped, on every screen that waited for it, and whether an open transaction was rolled back or the outcome is unknown. It closes that connection, keeps your text, and quits as usual. A fault while a file is written, such as an export or the history, leaves the connection and its transaction alone.
- Fixed: When the part of the workbench that reads the keys failed inside, or got an error from the terminal, the client stayed open and took no key, not even the one that quits. It now ends with exit code 70 and offers your text at the next start.
- Security: `ignatius sync` wrote into a destination that opens its sessions read-only, such as a profile with `read-only = true`. Such a profile is now refused before it connects. A standby, and a role or a database with `default_transaction_read_only`, are refused before anything is locked or written. Both end with exit code 2 and say why. **A script that relies on this** needs a destination that may write. `--dry-run` works as before.
- Security: `--environment production` and `--read-only` of `ignatius sync` are about the source, so a destination that you meant to protect was written to. A sync that writes is now refused with `--read-only`, and with `--environment production` when nothing classifies the destination, neither `--target-environment` nor its profile. **A script that uses them** gets exit code 2 until it says what the destination is.
- Fixed: A history file that could not be read looked like an empty history, and a statement that could not be written to it was not mentioned. The workbench now says both, the second with `[not in history]`.
- Fixed: Copying the statement at the cursor ended the client when the statement had no semicolon and ended in a letter such as `é`.
- Fixed: Running SQL with a double quote that is never closed, such as `SELECT "`, left the workbench at "Running" for good. PostgreSQL's error is now shown, as for any other mistake.
- Fixed: In a light terminal with 256 or more colours, three lines of the "Still running" question were black on a dark box. They now use the theme's text colour.
- Fixed: In a small light terminal with 256 or more colours, "+2 more" beside the counts of a screen such as Server activity was black on dark too, and the terminal's own background showed left and right of the box that asks for a name.
- Fixed: `--insert-table public.orders` wrote `INSERT INTO "public.orders"`, a table that does not exist. It now writes `"public"."orders"`. **A table whose own name holds a dot** needs quotes: `--insert-table '"a.b"'`.
- Improved: Typing in a large SQL buffer takes less time for each key, because the undo steps are no longer copied and the lines no longer counted again.
- Changed: Undo keeps up to 32 MiB of text besides its 200 steps, and always the newest step. **A large buffer has fewer steps than before**: about 63 at 512 KiB and 32 at 1 MiB.
- Improved: The program contains 12 fewer third-party packages, because unused parts of two libraries are left out.
- Fixed: In an array slice such as `a[x:E'2'::int]` or `a[:né]`, a part of the text after the colon was read as a `:name` parameter.
- Fixed: `ignatius browse --filter` accepts a semicolon, `--` or `/*` inside a text or a quoted name, such as `note = 'a;b'`, and a parenthesis inside a `$$` text. Such a parenthesis no longer passes the check for balanced ones.
- Fixed: `ignatius plan-history capture` refuses SQL that an older server setting would read as several statements, as the other commands do.
- Fixed: The table copies of the results line up when a column holds wide characters, such as Japanese.
- Improved: Completion in a large SQL buffer takes less work.
- Fixed: The results sort `money` and `interval` columns by value. They were sorted as text.
- Fixed: `ignatius browse --table` refuses other text around a quoted name, such as `app.a"b"`, which it read as `app.ab`. **A script that wrote it so** gets exit code 2.
- Fixed: In the data browser, `s` sorts by the selected column. It kept the first one. "Go to row" refuses `1,2,3`, which it read as 123.
- New: `ignatius seed` fills foreign keys of several columns with the values of one parent row. With `--insert` it refuses one that it cannot fill, such as a key to its own table, before anything is inserted.
- Security: The reviewed update of one cell checks again, inside the statement, that no table inherits from the one you change. One attached during the review could be changed too.
- Fixed: The routine runner scrolls to every notice of a call. It only counted the ones that did not fit.
- Fixed: A click in a scrolled editor moved the text under the pointer.
- Improved: The release and compatibility pages name `0.1.0-rc.3` as the published test version. The evidence of its build is kept in `release-evidence/runs/0.1.0-rc.3/`, byte for byte as published.

## [0.1.0-rc.3]

28 December 2026. A test version that replaces 0.1.0-rc.2: read its [release notes](release-notes/0.1.0-rc.3.md) first. They begin with what changes for scripts.

- Fixed: `Ctrl+C` right after `query --output` had made its `.partial` file could end the client there, without the message and exit `9` of an interrupted export. The statement is now cancelled and the partial file is named, as later in the export.
- Fixed: In `query` and plain mode, a `Ctrl+C` that reached the server between two steps of a statement, such as the check before one with parameters, stopped nothing, and later presses did not help. PostgreSQL is now asked again every second until the statement ends.
- Fixed: `Ctrl+C` just before `ignatius backup` started `pg_dump` could leave an empty `.partial` file, which the next backup asked you to remove. The backup now removes it, and exits `8`. A `Ctrl+C` that ends `pg_dump` at once is no longer reported as an error of `pg_dump`.
- Fixed: A `CREATE RULE` with several actions in parentheses was split at the semicolons between them. The rule failed, and **an action in the middle, such as a `DELETE`, could run at once**: in plain mode when each action stood on a line of its own, and with Run Statement when the caret stood in it. It is now one statement in `query`, plain mode, the workbench and `runbook`. On production such a rule is confirmed as one structural change, and `ignatius lint` no longer reports a `DELETE` or `UPDATE` without `WHERE` among its actions, as with a rule that has one action.
- Improved: Behind a proxy that pools by transaction, such as PgBouncer, a typed `SET` stays on the server session and reaches the proxy's other clients. The workbench, plain mode, `query`, `analytics` and `runbook` now warn when that happens, and name `SET LOCAL`. They also warn for `RESET`, `set_config`, `SET ROLE`, `LISTEN`, `PREPARE`, temporary objects, session advisory locks and cursors `WITH HOLD`. The SQL is sent as before. With `--format json`, `query` puts the warning on stderr as `shared_session_warning`.
- Improved: Supavisor, PgCat and Pgpool-II were tried as poolers beside PgBouncer ([what each does](docs/support/compatibility.md#connection-poolers)).
- Fixed: The row of counts at the top of the workbench screens is no longer cut in a narrow terminal. It goes on in a second row, as the keys at the bottom do. At 80x24 the server config, query performance, index advisor, WAL stats, connection pool, data masking, data sync and test data generator lost their last counts, and other screens did with long values. In a window too small for every row, the last one says how many counts are missing, and a warning such as `[WRITES: ALLOWED]` stays.
- Fixed: The tabs of the workbench screens are no longer cut in a narrow terminal. Their names get shorter, and where that is not enough only the open tab keeps its name. At 80x24 the last tabs of the index advisor, WAL stats, connection pool and server config were cut, and so was the `ANALYZE` or `ESTIMATE` mode of the plan diff. Server config shows its `Modified-only` badge only while that filter is on.
- Fixed: The maintenance runner scrolls to all notices of a run, with the arrow and page keys, `Home` and `End`, and says which rows it shows. At 80x24 it showed the first two notices of `VACUUM VERBOSE` and no way to the others.
- Fixed: On the Pub/Sub screen, `r` added every notification again that was already shown. Each is now shown once. When more than 500 arrived, the screen says how many older ones were dropped. `c` clears for good: the next `r` no longer brings them back.
- Fixed: A long list on the live progress screen follows the selected row, and a long payload on the Pub/Sub screen ends in an ellipsis where it is cut.
- Fixed: In plain mode with input from a pipe, `Ctrl+C` between two statements could end the client when the first statement had been answered at once. Now it only cancels a running statement there.
- Fixed: On Windows, the `gcp` sign-in said that `gcloud` is not installed when it was, because Google's package has a `gcloud.cmd` and no `gcloud.exe`. Ignatius now finds the package on `PATH` and starts it without a shell. When the package has no Python of its own, the message says so and names `CLOUDSDK_PYTHON`. A `gcloud.cmd` that a package manager puts in another folder is not followed: put the package's own `bin` folder on `PATH`.
- Fixed: Profiling in the routine runner (`p`) ignored the values that you set and called the routine with its defaults or `NULL`. It now uses them, shows the call it made, and clears the report when you change a value.
- New: `ignatius profile-routine` takes argument values with `-a`, as `run-routine` does.
- Fixed: The detail and hint of a notice, such as `RAISE NOTICE ... USING HINT` gives, were lost. `run-routine`, `profile-routine`, `query`, `maintain`, plain mode and the routine runner now show them under the notice. The JSON of `query`, `run-routine` and `profile-routine` has `detail`, `hint` and `context`. After a statement with parameters all three stay hidden, as the message does.
- Improved: The routine runner shows the returned rows before the notices, and counts the lines that do not fit. Its profile tab lists the notices of the sample call.
- Fixed: `run-routine`, `profile-routine` and `maintain` kept only the first 256 notices and did not say so. They now say on stderr how many are missing. When the call of `run-routine` or `profile-routine` fails, stderr shows the notices that came before the error.
- Fixed: On a table with inheritance children, `Ctrl+K u` in the Results pane could change a child's row together with the selected one, when both held the same key and the same old value. It is now refused before you type a value.
- Fixed: On a table with inheritance children, `Enter` and `d` in the data browser drafted an `UPDATE` or `DELETE` by key that also reached a child's row with the same key. The data browser now refuses it and says why.
- Fixed: Paging through a table with inheritance children, in `ignatius browse` and the data browser, could miss rows when the table and a child hold the same key. The cursor of such a table now also has `tableoid` and `ctid`. **A script that passes only the key to `browse --after`** gets exit `2` when several rows have that key: pass every value of `next_cursor`. Other tables are read as before.
- Fixed: `ddl`, `diff`, `docs`, `snapshot`, `partition status`, `restore-drill`, `fleet` and the object views could end with "could not open relation with OID" when another session dropped an object at that moment. They now read the catalogue again and leave the object out. Real damage to the catalogue is still reported.
- Improved: `ignatius listen` writes each notification when it arrives, to the terminal, a pipe or the `--output` file. Before, it showed nothing until the wait ended.
- Fixed: `ignatius listen` kept only the newest 500 notifications and did not say that it dropped older ones. It now writes all of them. When the program that reads the output is too slow and more than 10000 are waiting, it says how many are missing and exits `9`.
- Fixed: `listen`, `profile-routine`, `profile-queries`, `index-advisor`, `wal-stats`, `pool-stats`, `mask-rules`, `maintain`, `restore-drill`, `bench` and the other commands that write a report noticed an `--output` path that cannot be written only at the end, and lost the result. They now refuse it with exit `2` before they connect.
- Changed: `ignatius export` to standard output prints as it receives and no longer holds the result in memory: 200 MB of rows took 220 MB and now take 30 MB. **A script that reads an export from a pipe must check the exit code**, because an export that fails late leaves a part of the result there. It says so. A result under 64 KiB is still printed whole or not at all.
- Fixed: `Ctrl+C` during `ignatius restore-drill` left the scratch database behind. It now ends `pg_restore`, drops the database and exits `8`. It drops only the database that this run created, also when another one has taken its name. `--keep` still keeps it.
- Fixed: A double-click in the results or the object tree opens the row it was made on after you scrolled. The first click moved the list under the pointer, so the second one selected another row and opened nothing. A click on a visible row or column now leaves the list where it is.
- Fixed: On a terminal with only 16 colours, the workbench can be read on a light background. In a stock xterm (`TERM=xterm`), your SQL, the results, `[PROD]` and the table name in the question before a `DELETE` were white on white, and the themes `light` and `auto` did not help. Text now takes the terminal's own foreground, and only red and blue are used beside it. On a dark background, key names and the focused border are a readable blue. Every theme looks the same at this depth; `--color-depth 256` brings the theme back where the terminal can show it ([colour depth](docs/design/theme-tokens.md#colour-depth)).
- Fixed: In plain mode, `Ctrl+C` at a prompt drops the statement you are typing, says so and shows a new prompt. Before the first statement it used to end the client. After that it did nothing, so a dropped `DELETE` could still run with the next semicolon. At the production question it now sends nothing. `Ctrl+C` still cancels a running statement ([contract](specs/007-plain-line-mode/contracts/plain-mode.md#input-and-commands)).
- Fixed: Formatting, compacting and removing comments in the editor no longer change what a statement means. Formatting read `0x1F` as `0 x1F`, which returns 0, split `N'x'` and `U&'x'`, and joined `- -1` into `--1`, which is a comment, and `=:name` into `= : name`, which is no longer a parameter. Compacting joined the two parts of a string written over two lines, which the server rejects. Removing comments could join two words, or delete part of a value after a name such as `x$$`. In a buffer with Windows line endings, formatting one statement changed the line breaks inside its values, and wrapping a statement, for example in a count, indented them. A no-break space or another space that PostgreSQL reads as part of a name is no longer removed from the ends of a statement: it is sent, and the server may refuse it.
- Fixed: `ignatius history export --format sql` ends each statement with `;`, so the file runs. A statement ran together with the next one before. One that would take in the next, such as one that never closes a quote or a parenthesis, is written as a comment.
- Fixed: The Mermaid diagram of `ignatius docs` draws foreign keys the right way round: many orders for one customer. It showed many customers for one order, and gave a table of another schema the schema of the document. `ignatius diagram` no longer says that every customer must have an order. Both show a key that may be `NULL` as optional.
- Fixed: Where `pg_service.conf` has a service or a parameter twice, the first one counts, as in `psql`. The last one counted, so the two could reach different servers.
- Fixed: `connect_timeout=0` waits without a limit, as in `psql`. Every connection failed at once with it. **A value that is no whole number**, such as `10s`, is now refused. It was ignored without a word. `PGCONNECT_TIMEOUT` follows the same rules. The configuration still refuses `connect-timeout-seconds = 0`.
- Fixed: The reviewed row-level security script of `Ctrl+K t` writes `ALTER POLICY` for a policy that exists. It wrote `CREATE POLICY`, which failed. Its starter policy for a table without one now says that it restricts nothing until you change it.
- Fixed: The reviewed grant script of `Ctrl+K t` adds `WITH GRANT OPTION` only to the privileges that have it. It gave it to all of them when one had it. `ignatius audit` shows `SOME` for such a grant and names the privileges.
- Fixed: Reports in JSON say when they were cut short, as the text already did: `truncated` in `ignatius audit` and `backends_truncated_from` in `ignatius activity`. `ignatius diagram` says it on standard error for Mermaid, DOT and SVG.
- Fixed: A password pasted with the line break after it is accepted. The masked field kept the line break, and the server refused the password. The same goes for a one-line value of a `:name` parameter.
- Fixed: Inserting a result as a `VALUES` list says so when it holds only the first 200 rows.
- Fixed: `Ctrl+K _` opens the data browser on the selected table or view, or on the table of the selected column. With anything else selected it opened a table named `public.orders`. It now opens nothing and says what to select.
- Improved: The Pub/Sub screen (`Ctrl+K >`) lists the channels that the connection listens on, also after it was closed and opened again, and reports a failed `UNLISTEN`. It says that it uses only the channel `events`, and names the command for another one.
- Fixed: Sorting a result in the grid puts numbers where PostgreSQL puts them. 0.5 stood before 0, and `-Infinity` after -5. A column that mixes numbers and words has one order now: numbers first, then words. Before, its order changed with the order of the rows, and with many rows the sort could end the client.
- Fixed: The smallest and largest value in result analytics (`ignatius analytics`), and the `BETWEEN` that `Ctrl+K g` drafts from a column, are right when the column holds `NaN` or `Infinity`, or whole numbers of 16 digits and more. For 2, 10 and Infinity they gave 10 as the smallest.
- Fixed: `ignatius audit` and the security audit (`Ctrl+K t`) show a role that is no superuser every table grant, also those to `PUBLIC` and to other roles. They showed only the grants it gave or got, and could say that there were none.
- Changed: A space at the end of a line in `.pgpass` belongs to the password, as in `psql`. Remove one that is there by mistake.
- Changed: A schema in `search_path` without quotes becomes lower case, as PostgreSQL reads it, also from a URI, a service, `--search-path`, a profile and the workbench. Put a name with capitals in double quotes: `--search-path '"Sales"'`.
- Changed: `-f` refuses a SQL file that it cannot read, and more than 16 files. It opened an empty tab under that name, or left files out. An export path that begins with `~name/` is no longer taken for a folder in your own home.
- Fixed: A `WHERE` that the workbench drafts from a results filter ignores case in `col:=value` and `col:!=value`, as the filter does. Drafts of `WHERE`, `IN`, `ANY` and `BETWEEN` refuse float values that `extra_float_digits` has rounded, as drafts of `UPDATE` and `DELETE` do. A filter with more than 16 terms or 1024 bytes says that the rest does not apply.
- Fixed: In the editor, `toggle-statement-explain` removes `EXPLAIN` behind a block comment. It cut the comment open instead. `toggle-statement-distinct` says rightly what it did there. Replace All says when there were more than the 10,000 matches it replaces. Closing a tab leaves the other pane of a split on its own tab.
- Fixed: The plan comparison never shows a statement captured with `a` or `b` with the plan of the one before it. The nodes of a single plan, and the transaction and wraparound lists of the WAL screen, keep the selected row on screen.
- Fixed: The query of a waiting client in the Connection Pool screen keeps its words apart and wraps. The `Ctrl+K` guide leaves out a key that the configuration binds by itself, because it cannot be reached. Collapsing a filtered object tree keeps the selected schema. A setting that fails after the connection was lost no longer hides that it was lost.
- Fixed: YAML copies put quotes around text such as `0x1F`, `1_000` or `.inf`, which a reader took for a number, and escape characters that YAML does not allow.
- Changed: YAML and TOML copies refuse a result in which two columns have one name, as JSON copies do. A YAML reader kept only the last one.
- Fixed: `ignatius seed` writes values with an apostrophe unchanged in CSV and JSON lines, and quotes column names and line breaks in CSV. A column that chooses between a few values, such as an enum, uses all of them; some never came up. A given `--seed` therefore gives other rows than before.
- Fixed: `ignatius partition plan` reads the partitions of the one table. In a schema with more than 5000 it could leave out an expiry without a word. A table with more than 5000 is refused, and so is a `--table` with text around a quoted name, which it read as another name.
- Fixed: The `DROP` that `d` adds to the definition of a routine names its arguments, with one statement for each overload. PostgreSQL refused it for an overloaded function and skipped it for a procedure.
- Fixed: `ignatius lint` no longer takes `GRANT SELECT ON ALL TABLES` for `GRANT ALL`, or `REVOKE .. FROM a, b` for a cross join, and gives the right line for `missing-transaction`. The built-in check of a routine reads a statement to its end: it said that an `UPDATE` or `DELETE` with its `WHERE` on a later line changes every row. It no longer calls a parameter unused that the body uses as `$1` or in other case.
- Fixed: `ignatius run-routine` keeps the column names when a call returns no rows.
- Changed: `ignatius snippet add` refuses a name that you already use, and replaces your snippet only with `--force`. It replaced it without a word. It leaves the target of a link alone, refuses a name that could not be removed later, and keeps a title or description of several lines out of the SQL.
- Fixed: Tags of saved queries and descriptions of snippets are redacted like the texts beside them.
- Fixed: `ignatius docs` says that the document is incomplete when a schema has more than 5000 indexes, constraints, policies or references, and writes links and Mermaid diagrams that work for names with `_`, spaces or parentheses. `ignatius diagram` no longer shows a foreign key as one-to-one because of a partial unique index.
- Fixed: The index advisor screen suggests different names for indexes whose long names PostgreSQL would cut to the same 63 bytes. `mask-rules` no longer takes an `author` column for a secret.
- Changed: `ignatius maintain` refuses `--output` and `--format json` for `vacuum`, `analyze` and `reindex`, which ignored them.
- Fixed: `listen --format plain` escapes control characters on a terminal. Files and pipes get each payload as it was sent. Names of migrations are escaped wherever `migrate` prints them.
- Fixed: A filter in `browse` and the data browser takes column names in double quotes that hold an apostrophe or a parenthesis.
- Fixed: When `IGNATIUS_LOG` has an unknown value or the log file cannot be opened, Ignatius says so on stderr. An error in `config.toml` names its own line.
- Improved: The README and the install guide say that another tool has the command `ignatius` too, and how to tell them apart.
- Security: The files and the tag of every version after `0.1.0-rc.2` are locked on GitHub once published.
- Improved: The release and compatibility pages name `0.1.0-rc.2` as the published test version. The evidence of its build is kept in `release-evidence/runs/0.1.0-rc.2/`, byte for byte as published.
- Fixed: Every key after `Ctrl+K` now says why it did nothing. `Ctrl+K d` with no object selected, for example, says "Select an object in the tree first." Before, more than 40 of the 59 keys changed nothing on screen in some state, such as before connecting, with an empty editor or while a query ran. The keys that run SQL do the same.
- Fixed: In a terminal too short for all its keys, the `Ctrl+K` guide says which rows it shows and scrolls to the rest. At 80x24 it showed 22 of 59 keys and did not say that there were more.
- Fixed: `partition plan --expire-before` could propose to drop a partition that ends after the cutoff, or refuse a free interval as taken, when the server, database or role has a time zone other than UTC and the key is `timestamptz`. Bounds are now compared as moments.
- Fixed: `partition plan` took the partitions of a partition for partitions of the table itself. With `--expire-before` it could write `DROP TABLE` for one of them by the date of another key. `partition status` now counts them apart, and JSON has `level`.
- Fixed: The definition of an overloaded function shows every overload. It showed the oldest one, whichever you had chosen.
- Fixed: Copying a row or table as HTML or XML keeps line breaks and tabs. They became the letters `\n` and `\t`.
- Fixed: Comparing with a pinned result no longer calls an unchanged cell over 64 KiB, or columns past the 512th, a difference. A change after the first 64 KiB, which `result-diff` missed, now counts.
- Fixed: `ignatius runbook` refuses a file with more than 200 SQL cells. It ran the first 200, left out the rest without a word and exited `0`.
- Fixed: `ignatius seed` gives a foreign key values of the column it references. It always took them from the primary key, so a key to another unique column failed.
- Fixed: `sync` and `seed` place a table after its parents also when a parent is part of a foreign-key cycle. It could come first, and the copy or insert then failed.
- Fixed: A key bound with `shift+` and a letter, `shift+tab` or `alt+shift+` and a letter now works. Such a line in the configuration was accepted and did nothing. `shift+1` and the like are refused, because a terminal sends the character instead, and so is a letter without a capital of its own, such as `shift+ß`.
- Fixed: The import wizard's column list, and the lists of the Data Masking, Data Sync, Synthetic Seed and Connection Pool screens, keep the selected row on screen. `Space` could skip a column, or change a masking rule, that was not shown. The preview of the masking SQL says when there is more of it, and `Space` no longer changes a rule there, where no column is shown.
- Fixed: Connection details scroll in a terminal too short for them, and the border says which rows are shown. At 80x24 the TLS and authentication facts were cut off without a sign.
- Fixed: `a[1:n]` is an array slice again. Ignatius asked for a parameter `:n`.
- Fixed: `cargo xtask install` installs the binary that Cargo just built, also with another target directory. It could install an older one from `target/`.
- Fixed: Quitting the workbench while a statement, import, benchmark or other work of yours runs no longer leaves without a word. The first quit says what still runs, that `Ctrl+C` cancels it, and that the server may still finish it. The second quit leaves at once.
- Fixed: The status bar, the command palette and help show `Ctrl+K q` first for formatting. They led with `Ctrl+Shift+F`, which GNOME Terminal, Xfce Terminal and Konsole keep for their own search and others send as `Ctrl+F`. It still works where the terminal sends it. Help says the same of `Ctrl+Shift+D`, which duplicates a line.
- Fixed: `Ctrl+/` toggles the line comment in terminals without the Kitty keyboard protocol too. They send it as another byte, and it did nothing.
- Fixed: The password dialog shows its whole promise that the password is kept nowhere. Beside a long reason from the server, the end was cut off.
- New: For contributors, `scripts/mac-check/` lets an Apple silicon Mac of the owner test each commit of `main` in a throwaway virtual machine. It reports a commit status, and a failure opens an issue. A Mac that is asleep leaves the commit without a result, not red. The virtual machines can be on an external disk. It has been at work on the owner's Mac since 28 December 2026 ([how it works](docs/operations/mac-check.md)).
- Fixed: For contributors, the tests of the query plan view no longer fail when the test server cleaned its catalog a moment before.
- Changed: The program for Apple silicon Macs is built on an Intel Mac at GitHub, and then run on Apple silicon before a release. A release needs one of GitHub's scarce Apple silicon Macs for a few minutes, not four for up to an hour ([why the bytes differ](docs/operations/release.md#where-the-apple-silicon-archive-is-built)).
- Improved: For contributors, a build of everything takes 1.5 GB instead of 4.9 GB, and about 180 instead of 306 seconds. Development builds no longer carry debug information or incremental state, and both can be switched back on ([local development](docs/operations/local-development.md#what-a-build-leaves-on-disk)). The released program is built as before.
- Fixed: For contributors, two tests of the build identity failed when `CARGO_BUILD_BUILD_DIR` was set. With a shared build folder in the Cargo configuration, each run left three folders behind there.
- New: For contributors, [the constitution](.specify/memory/constitution.md#the-fire) opens with what the project is for: eight lines on beauty and building, for every agent that works here.
- Changed: For contributors, one macOS check, `Test on macOS`, runs the tests itself. If GitHub has no Mac, it fails and has to be started again by hand, instead of asking again on its own. A version tag starts only the release, and the weekly run is no longer red because a newer PostgreSQL image exists ([verification](docs/operations/verification.md)).
- Improved: The archives of a release are compiled without a build cache that other workflows share, and the job that signs them runs no code of the project. The security policy says what the provenance shows: which workflow signed a file, not how it was compiled ([decision](docs/architecture/decisions/0008-packaging-and-release.md#signing-apart-from-the-projects-code---28-december-2026)).
- New: [How Ignatius is built, tested and released](docs/operations/pipeline.md) is a page with pictures for everyone: how to verify a download, what each check of a pull request tells you, and what stops a bad change on its way to a release.

## [0.1.0-rc.2]

27 December 2026. A test version that replaces 0.1.0-rc.1: read its [release notes](release-notes/0.1.0-rc.2.md) first.

- Security: The plain password prompt and the prompt for a hidden parameter turn the terminal echo off before they show the question. Before, a key typed in the moment between the two could appear on the screen.
- Fixed: `snapshot check` no longer says "NO DRIFT" when a snapshot reached its limit, such as 500 tables. It says "INCOMPLETE" and exits with 1, unless `--fail-on never` is given. For a larger database, make a baseline for each schema with `snapshot capture --schema` and check against that.
- Fixed: The generated `ALTER SYSTEM` keeps the items of a list apart, for example in `shared_preload_libraries`. It wrote them as one name, and a server with such a setting does not start. The same was true for an empty list: there the statement is now `ALTER SYSTEM RESET`.
- Fixed: The lock tree of `activity` lists each session once. A long queue on one lock could use all memory. A line also says how many sessions it blocks.
- Security: A password written without quotes is hidden to its end, also when it holds `&`, `"` or an escaped space, and so is one that a shell or JSON quotes in parts. `plan-diff` for one query escapes the names in the plan. The reviewed row-level security script quotes role names, and no longer takes a role named "PUBLIC" for everyone.
- Improved: For contributors, a red check now says much more often that the code is broken. The macOS tests of every change run on Intel Macs, because GitHub often has no Apple silicon free and reported that as a failure. Apple silicon is tested by hand before a release. A merge no longer cancels the checks of the one before it, an update by Dependabot no longer fails for the licence texts between releases, and seven tests no longer fail by chance.
- Fixed: For contributors, `cargo xtask release validate` called every catalogue invalid that begins with a ready or published record, "with 0 issues", so a release could not be recorded in `release-notes/catalog.json`. It now accepts such a record when it passes what `release check` asks for, and no longer accepts one that does not. The manifest tasks name each fault of such a record once, not twice.
- Improved: The README, the security policy and the compatibility page say that a test version is published, how it is signed and what is still untested. The evidence of its build is kept in `release-evidence/runs/0.1.0-rc.1/`, byte for byte as published. The threat model no longer says that nothing is signed.
- Fixed: For contributors, a push from a linked git worktree with the pre-push hook on ran the tests with the variables that git sets for a hook. Tests that make a repository of their own then acted on the real one. They could set `core.bare` to `true` in it, add commits by "fixture" to the branch of that worktree, and move `origin/main` and the tag of this version. The hook and those tests now clear the variables. To repair a clone where git says "this operation must be run in a work tree", run `git config core.bare false` in it. Then look for such commits with `git log --all --author=fixture`, and compare your tags with `git ls-remote --tags origin`, before you push again.
- Changed: For contributors, `docs/status.md` is a short page with the current state, and a test keeps it under 200 lines. Its history is in `docs/status/archive/`, and a new entry is a file of its own ([where it goes](docs/status.md#where-a-new-entry-goes)).

## [0.1.0-rc.1]

25 December 2026. A test version: read its [release notes](release-notes/0.1.0-rc.1.md) first.

- New: Test version `0.1.0-rc.1`, the first with binaries to download, for Apple silicon Macs, Windows x64 and Linux x64. Each has a checksum, a Sigstore signature and GitHub build provenance ([notes](release-notes/0.1.0-rc.1.md)).
- New: For the owner, `.github/workflows/release-publish.yml` publishes a signed candidate. It is started by hand, checks every file again and needs the approval that [ADR-0008](docs/architecture/decisions/0008-packaging-and-release.md#owner-approval-of-010-rc1---2026-12-25) records. It is the only workflow that can write to the repository, and only in its last job.
- Changed: For contributors, every pull request now gets tests from a dedicated principal QA engineer. The owner's own are merged on that sign-off and green checks, and all others wait for the owner ([how it works](docs/operations/agent-playbook.md#quality-assurance-on-every-pull-request)).
- New: For contributors, `IGNATIUS_DEV_PORT` gives a git worktree its own pair of disposable PostgreSQL servers, so `cargo xtask test` and `cargo xtask verify` can run in several worktrees at once. Unset, every checkout still shares the pair on ports 55432 and 55433 ([local development](docs/operations/local-development.md#servers-for-one-checkout)).
- Improved: For contributors, the `Test on macOS` check no longer fails because GitHub had no Mac to run it on. It asks for another one and stays pending meanwhile ([verification](docs/operations/verification.md)).
- New: Added root `THIRD_PARTY_NOTICES.md` covering `aws-lc-rs` 1.20.0 / `aws-lc-sys` 0.48.0 (including BoringSSL, OpenSSL/SSLeay, `mlkem-native`, `mldsa-native`, Fiat Cryptography, `s2n-bignum`, Jitter Entropy RNG, and CC0 notices), bundled `SymbolsNerdFontMono-Regular.ttf` v3.5.1, and vendored `tokio-postgres` 0.7.18 ([ADR-0004](docs/architecture/decisions/0004-tls-and-trust.md)).
- New: Added non-publishing `.github/workflows/release-sign.yml` (`workflow_dispatch`-only, pinned commit SHAs, no `contents: write`) implementing owner-delegated ADR-0008 Sigstore keyless signing, GitHub SLSA v1 provenance attestation, structural binding checks, and independent cryptographic verification ([ADR-0008](docs/architecture/decisions/0008-packaging-and-release.md)).
- Fixed: Signing a tagged release could not work. `release-sign.yml` refused every run that a tag had started, and looked for the dependency inventories in a folder that `release.yml` does not keep. It now accepts only a finished candidate from the ref it signs as, `main` or the version tag, and needs that candidate's repeat builds to have matched ([release](docs/operations/release.md#owner-release-decision-checklist-adr-0008)).
- Fixed: The record of a tagged candidate was always `blocked`, because every hosted job checks out a detached commit. A detached commit now counts as clean when the version's own `v` tag points at it, and a detached checkout with changes is reported as modified.
- Improved: When GitHub gives a macOS release job no machine, **Re-run failed jobs** now completes the same candidate. Before, the whole rehearsal had to start again. A target that already kept its archive refuses to build a second one under the same name.
- Improved: A version tag that does not match `Cargo.toml`, `main` and one changelog heading stops the release workflow in its first job. `release-notes/validate.sh` refuses a second heading for the same version.
- New: `THIRD_PARTY_LICENSES.txt` holds the licence texts of the Rust crates in the release binaries, which `THIRD_PARTY_NOTICES.md` did not cover. `scripts/third-party-licenses.py` writes it, and the release workflow checks it against `Cargo.lock`.
- Fixed: The Results pane now displays the live `Running` status (or `Previous result` when retained rows remain) instead of leaving `Failed` in the title while a new query executes after a failed run outside a failed transaction.
- Fixed: The Query Benchmark overlay now animates its running marker while a benchmark is executing.
- Fixed: Unicode and ASCII ER diagram cards no longer clip the last character of their widest column row.
- Fixed: The workbench Schema Diff overlay now discovers schemas from the connected Object Tree, defaults to comparing two distinct schemas when available, shows the active comparison pair in the header, and lets you cycle source (`[a]`), target (`[b]`), or swap (`[x]`).
- Fixed: `migrate apply` could record a file as applied although the file had ended its own transaction, for example with `ABORT` or `END`. Such a file is now refused before any file runs, and the server is asked after each file whether the transaction is still the same one. `ON COMMIT DROP`, `BEGIN ATOMIC` bodies and a column called `release` are now accepted. An error in one file names the files the run had already committed ([migration authoring](docs/design/migration-authoring.md)).
- Fixed: A setting or role that one migration changed, such as `search_path`, reached the next file of the same run. Every file now starts with the values the run started with. A file that relied on an earlier file's `SET` must now set it itself.
- Fixed: `migrate` read a ledger that the `search_path` does not reach as an empty one and could run applied migrations again. It now refuses and names the schema. `migrate plan --to` is honoured with `--format json`, a file such as `001_a.SQL` is named instead of ignored in silence, and `migrate verify` counts applied and pending files apart.
- Fixed: `diff` and the schema diff screen compared constraints and indexes by name only, so a changed `CHECK`, foreign key action or index read as "Schemas are identical". Definitions now count, sequences are compared too, names match exactly, and a schema that does not exist is refused. Every output lists what is not compared ([compatibility](docs/support/compatibility.md#schema-comparison-and-ddl-scripts)).
- Fixed: The script that `diff` writes now runs and leaves no difference in what is compared: composite keys, partial and composite unique indexes, identity and generated columns, and foreign keys last. It changes the source schema into the shape of the target. Before, it named the target schema. It no longer uses `DROP TABLE ... CASCADE`, which could take a view with it. It names the partitions that go with a dropped table, and a text that is too long for its new type stops it instead of being cut off.
- Fixed: `ddl` writes a schema in an order that runs: foreign keys after all tables, triggers after their functions, views after what they read. Identity and generated columns, partitions, inheritance, domains, composite types, rules, policies and comments are written. What it does not write is named in the script and on standard error. A table without columns no longer fails the whole schema.
- Fixed: `.github/workflows/release.yml` no longer triggers ShellCheck `SC2337` warnings in `actionlint`.
- Improved: Redesigned `docs/assets/banner-dark.svg` and `docs/assets/banner-light.svg` (generated deterministically by `scripts/render-banner.py`) with a mathematically projected isometric keystone monolith emblem, quiet editorial typography, and reduced-motion-aware CSS.
- Improved: The README now opens with a recording of the workbench in use and plays one for each main workflow: query plans, lock chains, reviewed edits, error recovery, themes, cancellation and schema drift. They are GIFs, because some places a README is read show only the first frame of an animated PNG. Each has a still for readers who prefer reduced motion. Every recording presses real keys through the real keymap and draws the real screen; the server's answers are scripted.
- Fixed: The README said `Ctrl+P` also searches saved queries, history and connection profiles. Those have their own pickers: `Ctrl+K o`, `Ctrl+K s` and `Ctrl+K n`. It also said only destructive DDL asks for the database name on a production profile; `DELETE` does too.
- Security: TLS 1.3 connections now offer the hybrid post-quantum key exchange `X25519MLKEM768` first, so a recorded session is protected against later decryption by a quantum computer when the server offers the group. The TLS provider changed from `ring` to `aws-lc-rs`, which adds a C library to the build ([ADR-0004](docs/architecture/decisions/0004-tls-and-trust.md)). PostgreSQL does not offer the group by default: it needs PostgreSQL 18 built against OpenSSL 3.5 or later and `ssl_groups` including `X25519MLKEM768`. Other servers get a classical group and still connect. Certificates stay classical.
- Security: The connection details, the plain connection summary and the `--check` report now name the TLS key exchange group a session negotiated, for example `TLS TLSv1.3 verify-full X25519MLKEM768`, and call a session post-quantum only when that group was read back and is one. PostgreSQL cannot report it, so it is read from the client's own TLS 1.3 handshake. A TLS 1.2 session shows the group as not read back, which claims neither classical nor post-quantum ([ADR-0004](docs/architecture/decisions/0004-tls-and-trust.md)).
- Security: Reports printed names and text from the server as they came, so a table name or a query could control the terminal or add a line of its own. `activity`, `audit`, `cluster`, `diagram`, `diff`, `fleet`, `growth`, `index-advisor`, `listen`, `maintain progress`, `mask-rules`, `migrate status`, `partition status`, `pool-stats`, `profile-queries`, `replication`, `restore-drill`, `seed`, `sync` and `wal-stats` now escape them. A line break shows as `\n`. JSON output is unchanged.
- Security: `ddl`, `diff`, `mask-rules`, `partition plan` and `seed` no longer show their output on a terminal when a name or text in it holds hidden control or bidirectional characters. They stop with exit code `2` and name the first line that does. The output is unchanged and exact in a pipe and in a file. A refused `seed --insert` inserts nothing.
- Security: The Arabic letter mark (`U+061C`), which can reorder what is read, is now escaped wherever a value or name is shown. It was printed as it came.
- Security: A line break in a name could end a comment in a generated SQL script, and the rest of the name ran as SQL when the script was applied. This affected `diff`, `seed` and `partition plan`, the scripts of the activity, audit and publication screens, and the batch plan of the table browser. Names in comments are now escaped. The statements are unchanged and exact.
- Security: Names holding a `"` were written into SQL without doubling it, so a crafted `NOTIFY`, `LISTEN` or `UNLISTEN` channel could run a second statement, and a `COPY` table or column name could change the statement. Maintenance, index advisor, routine call and `plpgsql_check` SQL had the same flaw. Every name now goes through one identifier quoter. This predates the M122 to M126 milestones.
- Security: With `standard_conforming_strings` off, a stored value holding a backslash could close a client-built literal and run as SQL. A Data Browser page request did this with no review, and `LIKE` drafts, result-filter drafts, exports, reviewed DDL and `COPY` options had the same flaw. Every client-built literal holding a backslash is now written as an `E'...'` string. A Data Browser page is refused when its filter would swallow a cursor value under that setting.
- Security: With the setting off, SQL that looks like a read could run a write. Production reviews and refusals, plan, plan diff, benchmark, `\watch`, result refresh, runbooks, query wraps and source-column mapping now also read SQL that way. See the string limitations in [compatibility](docs/support/compatibility.md).
- Security: The maintenance screen (`Ctrl+K >`) showed a production guard that nothing enforced, so `Enter` ran `VACUUM FULL` or `CLUSTER` on a `prod` connection at once. The routine runner (`Ctrl+K (`) did the same for a call with rollback off. Both now open a review and need the exact database name typed, once per run, for what the CLI refuses without `--confirm-production`, plus `CLUSTER`. `VACUUM`, `ANALYZE`, `REINDEX CONCURRENTLY` and calls with rollback on still run at once.
- Security: `analytics` and `plan-diff --analyze` now ask before they change a production target, as `query` does. A statement that is not a read is refused with exit `2` unless `--allow-write` is given, or `--read-only` has the server refuse the write. `profile-queries --reset` needs `--allow-write` there too, and is refused with `--read-only`. In the workbench, an analysed plan comparison and a benchmark with rollback on are refused for such a statement on a `prod` connection. ([production safety](docs/support/compatibility.md#production-safety))
- Security: `SELECT ... INTO`, which creates a table, no longer counts as a read. On a production target it needs the same confirmation or flag as `CREATE TABLE`, in every command and in the workbench.
- Security: Connection parameters that would change the server, the protection or the meaning of a connection are refused with exit `3` instead of ignored: `hostaddr`, `require_auth`, `ssl_min_protocol_version`, `ssl_max_protocol_version`, `sslcertmode`, `sslnegotiation`, and their `PG*` variables. A value that asks for what happens anyway is accepted, now also `gssencmode=disable`. A script that sets one of the others has to drop it. ([the list](docs/support/compatibility.md#server-options-and-refused-parameters))
- Changed: `options` and `PGOPTIONS` now apply `statement_timeout`, `lock_timeout`, `idle_in_transaction_session_timeout`, `search_path` and `default_transaction_read_only=on`. Anything else in them is refused by name. Before, all of it was ignored.
- Changed: Every command says once on standard error which connection parameters it does not apply. Before, only `connect --check` and `doctor` did. `passfile` in a service file is now used.
- Security: A connection string that cannot be parsed is refused without repeating any part of it, and the message says how to write special characters in a password. A connection string given as the database name, also one that lacks `postgres://`, is refused.
- Security: The statement history no longer keeps a statement that holds a password in a connection URI, such as `CREATE SUBSCRIPTION` or a call of `dblink`.
- Fixed: `COMMIT`, `END` and `PREPARE TRANSACTION` in a failed transaction were reported as completed, although PostgreSQL had rolled everything back. The editor, plain mode and `query` now report an error, with exit `7`, and the history says `rolled back`.
- Fixed: A connection string with a backslash before a non-ASCII character no longer ends Ignatius with a panic.
- Fixed: On Unix, `SIGINT` and `SIGHUP` from outside now restore the terminal and keep unsaved drafts, as `SIGTERM` does. `Ctrl+C` typed in the workbench is unchanged.
- Fixed: `migrate apply` and `run-routine` exit with `4` when the server ends their session, not with `7`.
- Fixed: `config validate` refuses a profile with an unknown field, a bad value or an unknown `auth` provider, as every command that uses the profile does.
- Changed: `p` no longer does anything on the maintenance screen. It ticked a confirmation that was never read, and a confirmation is no longer something that can be left switched on. The guard line now says whether the next run asks.
- New: Choose the table on the maintenance screen (`Ctrl+K >`, tab 2). It starts from the table selected in the Object Tree, `t` types another name and `d` chooses the whole database. Before, no table could be chosen, so `VACUUM FULL` and `CLUSTER` always covered the whole database and `REINDEX` always failed.
- Changed: The maintenance screen no longer falls back to the whole database. With nothing chosen, or after clearing the name, `Enter` runs nothing and says so. Press `d` first to maintain the whole database.
- Fixed: Maintenance from the workbench was cancelled after 30 seconds, or after 5 seconds waiting for a lock, because it ran on the object tree's connection. It now runs on your query connection, under that connection's own `statement_timeout` and `lock_timeout`, which the screen shows. `Ctrl+C` cancels a run. The screen stays open until the run ends, and maintenance does not start while a transaction is open.
- Fixed: `ignatius maintain`, `run-routine` and `sync` were cancelled after 30 seconds in one statement when no `statement_timeout` was configured. They now set no limit of their own. A limit you configure still applies, and they now also read `[query] statement-timeout-ms`. **A script that relied on the 30 seconds should pass `--statement-timeout 30s`**, and for the destination of `sync` set it in that address or profile.
- Fixed: `Ctrl+C` during `ignatius maintain` or `run-routine` ended the client but left the command running on the server with its locks. It now cancels the command there and exits `8` once PostgreSQL confirms. If the request cannot be delivered, or a second `Ctrl+C` ends the wait, the exit code is `4` and the message says that the command may still be running.
- Fixed: `Ctrl+C` during `ignatius sync` ended the client but not the statements on the servers, and a waiting `TRUNCATE` kept its place in the lock queue. It now cancels on the source and the destination, rolls the destination back and exits `8` once both confirm. Without a confirmation the exit code is `4`. A commit that was already sent cannot be cancelled, and is never reported as if it were.
- Fixed: `ignatius sync` copied columns by position, so a destination with another column order or other types could receive wrong values and still be reported as completed. Values now go to the column of the same name. A different set of columns or types, also inside a domain, an array, a range or a composite type, is refused before anything is written, also in a dry run with `--target`.
- Changed: `ignatius sync` refuses if triggers on the destination would run, because they can change the copied rows. It names them. **Pass `--allow-triggers` to let them run**, and the report says that they did.
- Fixed: `ignatius sync` with a role under row-level security copied only the rows that the role sees. It now refuses, as `pg_dump` does.
- Fixed: `--table` of `ignatius sync` and `seed` took every table of that name in any schema, and a wrong name copied nothing with exit `0`. It now stands for exactly one table, accepts `schema.name`, and refuses a name that fits none or several. `seed --table` no longer ignores upper and lower case.
- Fixed: `ignatius sync` failed on a partitioned table with a foreign key, or counted its rows twice. A partitioned table is now copied as one table, into whatever partitions the destination has.
- Fixed: `ignatius sync --truncate` on a table with inheritance children also emptied the children. Only the selected table is emptied now.
- Changed: `ignatius sync` reads all tables in one snapshot of the source, so related tables agree on a busy source. Its report names the sequences it leaves behind, a dry run says `DRY RUN`, and a failure names the table.
- Fixed: `ignatius sync`, `seed --insert` and `run-routine --rollback false` found out that `--output` cannot be written only after the commit, and exited `70`. The path is now checked before the command connects.
- Fixed: `ignatius seed --insert` failed on tables with generated or identity columns and on tables that already have rows. Types without values, such as `jsonb`, are now refused before the insert, and the column is named.
- Fixed: The workbench sync screen offered switches for a live transfer it cannot run. It now says that it shows the plan only.
- Fixed: An import that PostgreSQL refused before it read any data, for example in a read-only session, without permission on the table or after a lock timeout, closed the connection. The session now stays open.
- Security: `ignatius backup`, `restore` and `restore-drill` now pass the TLS policy of the connection to `pg_dump` and `pg_restore`: `sslmode`, the root certificate, and the client certificate and key. `--dry-run` shows them. The tools previously connected with their own defaults. **`verify-full` without `sslrootcert` now needs client tools 16 or later, and `verify-ca` needs `sslrootcert`**; otherwise the command stops with exit `6` before it connects. Every host of a multi-host target and `target_session_attrs` are passed on too ([backup and restore](docs/support/compatibility.md#backup-and-restore)).
- Changed: `ignatius restore` into a production-classified target now needs `--confirm-production`, as `import` does. **A script that restores there needs the flag.** `restore` and `restore-drill` refuse a read-only connection.
- Changed: `ignatius restore --create` always restored into the database named in the archive, not into the target. The help now says so. It is refused when that database already exists, and together with `--clean`, which would drop that database.
- Fixed: `ignatius backup --force` emptied the existing backup before the new one had worked, and a failed backup left a cut file under the final name. The backup is now written to a `.partial` file that only its owner can read, and takes the final name when it is complete. `--force` no longer writes to a device or a pipe.
- Fixed: `ignatius restore` reported a failure, and `restore-drill` always failed, on PostgreSQL 14 to 16 with client tools 17 or later, because `pg_restore` sends a setting those servers do not know. That single error no longer counts. Any other one still does.
- Fixed: `ignatius backup` and `restore` exited `70` for every failure. They now exit `5` for a rejected login, `4` for a server that cannot be reached, `6` for TLS, `7` for any other error of the tool, `8` after `Ctrl+C` and `2` when the tool is not installed. A failed restore says that the database may hold only a part of the archive.
- Fixed: `ignatius backup --schema` and `--table` could not find a name with capitals. A name is now matched exactly. **A pattern such as `app_*` is no longer expanded, and `PUBLIC` no longer means `public`.** A table name with a dot or an opening `"` is still read by `pg_dump` as typed.
- Changed: In TSV files, `ignatius import` and `export` now write and read NULL as `\N`, as PostgreSQL does. An import stored the text `N` in place of each NULL of a file made by `COPY` or `psql`, and an export wrote NULL and the empty string alike. **For a TSV file whose empty fields mean NULL, or a script that expects them, pass `--null ''`.** CSV is unchanged.
- Fixed: `ignatius import` guessed the delimiter of a CSV file from its data, so a file with one column failed when a value held a semicolon. Only the header line now counts, only when it holds no comma, and the command says what it found. **With `--no-header` it is a comma unless `--delimiter` says otherwise.**
- Fixed: `--delimiter` used the first byte of whatever it was given, so `'\t'` meant a backslash. `\t` now means a tab. More than one character, and a delimiter for TSV or binary, is refused.
- Fixed: `ignatius export ... | head` exited `70` with a broken pipe error. It now exits `0`, as `query` does.
- Improved: `ignatius import` reads the file as it sends it. A 326 MB file took 340 MB of memory and now takes 30 MB. An import from a pipe and an export to standard output still hold everything in memory.
- Fixed: `ignatius import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse`, `plan-diff` and `restore-drill` used `connect-timeout-seconds`, 10 by default, as a limit on each statement when no `statement_timeout` was configured. A migration or export that needed longer could never finish. They now set no limit of their own, and read `[query] statement-timeout-ms`. **A script that relied on the 10 seconds should pass `--statement-timeout 10s`.** `migrate apply` now also waits as long as it takes for another run to finish; `--lock-timeout` limits that wait.
- Changed: `ignatius activity`, `audit`, `cluster`, `ddl`, `diagram`, `diff`, `docs`, `growth`, `partition`, `replication`, `snapshot` and `migrate status`, `plan` and `verify` now limit each statement to 30 seconds, as the object tree does. **If you raised `connect-timeout-seconds` above 30 to give one of them more time, set `statement-timeout-seconds` or pass `--statement-timeout`.**
- Fixed: `Ctrl+C` during `ignatius import`, `export`, `migrate apply`, `bench`, `analytics`, `runbook`, `browse` or `plan-diff` ended the client but left the statement running on the server. It now cancels it there, sends no further statement, and exits `8` once PostgreSQL confirms. A cancelled `runbook` still writes its report.
- Known limitations: `Ctrl+C` during `ignatius restore-drill` ends the client, but PostgreSQL finishes the statement it is running, so the scratch database can stay behind.
- Fixed: One stored procedure in the database broke the routine runner. `ignatius run-routine` and `profile-routine` panicked on a procedure, and the workbench list (`Ctrl+K (`) never finished loading for any routine. Procedures can now be listed, called and profiled, including those with `OUT` parameters.
- Fixed: In the workbench, a routine call with rollback off could not keep a write, because it ran on the object tree's read-only connection. It now runs on your own session, and is refused while a statement or transaction is open there or when that session is read-only. `Ctrl+C` cancels it. With rollback on, a call still uses the read-only connection.
- Fixed: The routine runner screen says why a list, a call or a profile failed. It showed nothing before. A failed call with rollback on also no longer makes every later request on that connection fail, and the workbench runs the overload it shows rather than the first one with that name.
- Fixed: `ignatius run-routine` and `profile-routine` called the first match for an overloaded name, so the wrong routine could run, and `--rollback false` kept its changes. Such a name is now refused with exit `2` before anything is called, and the message lists each signature. Pass one to choose, such as `'public.f(integer, text)'`; PostgreSQL reads the types, so `int` works too. **A script that passes an overloaded name now needs a signature.** `p` in the workbench routine runner profiles the overload it shows.
- Fixed: A routine profile hid a failed sample call behind `0.00ms` and `Rollback: YES`. The table, the JSON and the workbench profile screen now say that it failed and why. In JSON, `elapsed_ms` is then `null` and the new `sample_call_error` holds the message and SQLSTATE. The exit status is still `0`.
- Fixed: A routine profile reported a failed sample call for every trigger and event trigger function, although nothing was wrong with it: PostgreSQL only runs one from a trigger. The call is no longer made. The table, the JSON, the workbench profile screen and `--verbose` say so and why. JSON has a new `sample_call_skipped` with the reason, and for such a function `invocation_sql` is now `null` and `rolled_back` is `false`.
- Fixed: A routine profile named `plpgsql_check` as its profiler whenever the extension was installed, even when it had failed or found nothing and the findings came from the built-in checks. The table, the JSON and the workbench profile screen now name the analyzer the findings came from, and give the reason when `plpgsql_check` failed, as it does for a routine in another language. JSON has a new `analyzer` and `plpgsql_check_error`.
- Fixed: Findings from `plpgsql_check` now show the kind of statement they are about, and its errors are reported as errors. Before, the statement was never shown and every finding was a warning.
- New: A routine profile checks a trigger function with `plpgsql_check` against every table whose trigger uses it, with that trigger's transition tables, and each finding names the tables and triggers it came from. Before, the extension always refused such a function. When no trigger uses it, the report says that is why. JSON findings have a new `tables`.
- Improved: `plpgsql_check` findings show the extension's detail and hint, which often say how to fix the problem. JSON findings have a new `detail` and `hint`.
- Fixed: A routine profile could not use a `plpgsql_check` installed in a schema outside the search path. It now calls the extension in the schema the server reports.
- New: The routine runner (`Ctrl+K (`) takes argument values. On the arguments tab, `v` types a value, `n` sets `NULL` and `u` goes back to the default. Before, every call used each parameter's default, or `NULL`. The screen now shows whether a parameter has a text, an empty text, `NULL`, its default, or nothing set.
- Security: A routine argument that began with a quote was written into the call as raw SQL, so it could add statements of its own. With rollback on they were undone, unless the value also held a `COMMIT` before and after them. Every value is now one string literal.
- Changed: `ignatius run-routine -a` passes a value exactly as given, for PostgreSQL to read as the parameter's type. `007` no longer reaches a `text` parameter as `7`, and a value for a `character` or `bit` parameter is no longer cut to its first character. **`1.5` for an `integer` is now an error instead of being rounded, and an expression such as `'a' || 'b'` is passed as text.** `null` and one whole SQL string such as `'it''s'` keep their meaning.
- Fixed: The routine list in the routine runner (`Ctrl+K (`) did not scroll, so in a database with many routines the selected one could be off screen. The list now follows the selection and shows its position, such as `Routines (17 of 240)`. The profile report now scrolls with `Up` and `Down`, which moved the routine list instead.
- Fixed: The routine runner (`Ctrl+K (`), security audit, schema diff and import wizard cut their key hints where the row ended, so in an 80-column terminal keys such as `[Esc] Close` could not be read. The keys now wrap onto another row. In ASCII mode these screens name the arrow keys `Up/Down`, where they drew `↑/↓`. The step tabs and list columns of the routine runner are no longer cut or out of line.
- Fixed: The index advisor, WAL observability, connection pool, data masking, data sync and synthetic seed screens also show every key in an 80-column terminal, on a second row where one is too short, and name the arrow keys `Up/Down/j/k` in ASCII mode. The import wizard's border and the WAL observability divider are now ASCII there too.
- Fixed: The maintenance, schema diagram, server activity, query performance, snippet library, logical replication, server config, data browser, plan diff, schema snapshot and SQL runbook screens cut their keys in an 80-column terminal, `[Esc] Close` among them. They now show every key, on more rows where one is too short, and so do the result analytics, result diff, benchmark and lint screens in a narrower one. Maintenance uses shorter tab names where the long ones do not fit.
- Fixed: Query performance (`Ctrl+K %`) showed no keys when `pg_stat_statements` is missing, and in an 80-column terminal its reset prompt was cut before the key that cancels it.
- Fixed: **Exporting rows (`Ctrl+K e`) and saving a query (`Ctrl+K w`) said nothing when they worked.** The footer now names the file, and for an export the number of rows, until the next key.
- Fixed: `/` with the results in focus did nothing, although the keymap says it filters the rows. It now does what `Ctrl+K f` does there.
- Fixed: The routine profiler showed only the first ten lines of a routine's source, without saying so. It now shows all of it, and `Up` and `Down` scroll it.
- Fixed: A notice of several lines, such as those of `ANALYZE VERBOSE`, ran together on the maintenance screen. Each line now has a row of its own.
- Fixed: The header could show a running clock, such as `0.0 s`, while nothing ran.
- Fixed: The signature of a set-returning routine read `SETOF SETOF text`, in `ignatius run-routine` and `profile-routine` too.
- Fixed: After maintenance (`Ctrl+K >`) or a routine call that returned server notices, the footer said `Notices: 5 abandoned` although the screen showed all five. They now count as delivered. Each says its number, such as `Notice 2 of 153`, because a small terminal shows only the first ones.
- Fixed: On the arguments tab of the routine runner, the rollback mode was cut in an 80-column terminal or beside a long routine name. On production that hid the word `PROD` in `asks first on [PROD]`. It now has a row of its own.
- Fixed: A `NULL` and an empty text returned by a routine looked the same. The routine runner now puts each returned value in quotes and leaves `NULL` without them, and the `ignatius run-routine` table shows `[null]`, as `ignatius query` does.
- Changed: **`ignatius run-routine --format json` now writes a returned `NULL` as `null` in `rows`, where it wrote `""`.** An empty text is still `""`, and every other value is still a string. A script that expects only strings there must accept `null`.
- Security: The tables of `ignatius run-routine` and `profile-routine` wrote text from the server to the terminal as it came. A returned value, a notice, a column name or a line of the routine's source could move the cursor, clear the screen or forge output. Control and text-direction characters in them are now escaped, as `ignatius query` does.
- Changed: **In those two tables a line break inside a value or a notice now shows as `\n`, and a tab as `\t`, so each record is always one line.** A table written with `--output` holds the same escaped text. `--format json` still gives every value exactly.
- Security: Error messages wrote the server's own words to the terminal as they came, for every command. Whoever could raise an exception or name a table could clear the screen or add a line that read as advice from Ignatius. The `connect --check` report and the messages of `ignatius maintain` did the same. Control and text-direction characters in them are now escaped. The `--json` form of an error is unchanged.
- Changed: **When an error or a maintenance message runs over several lines, each line after the first now starts with `|`**, so it cannot pass for a line of the report around it. A tab in it shows as `\t`.
- Fixed: `ignatius growth` failed with exit `70` when any table had no TOAST table, such as one with only integer columns. Such a table now shows 0 TOAST bytes. A table rewritten during the audit shows `?`, and `null` in JSON, because its TOAST size is not known then.
- Fixed: Dropping an object while a report read it could end the report. `index-advisor`, `docs`, `diff`, `ddl`, the object tree and the definition view crashed, and `growth` and `partition` failed with exit `70`. The dropped object is now left out. When PostgreSQL itself raises an error for it, the report still ends, with that error and exit `7`. Run it again. `snapshot` recorded such an index or constraint with an empty definition, which a later check would report as drift.
- Fixed: `ignatius profile-queries` crashed for a role without `pg_read_all_stats` as soon as another role had run a statement, and `ignatius maintain progress` crashed while another role ran `VACUUM`, `CLUSTER` or `CREATE INDEX`. The two screens in the workbench had the same fault. The hidden identifier is now `null` in JSON, and the hidden phase shows as `unknown`.
- Fixed: `ignatius wal-stats` and its screen showed zero WAL records and bytes on PostgreSQL 18, which moved two columns they read. They now show the counters, and take the WAL write and sync times from `pg_stat_io` there.
- Fixed: `wal-stats` named the oldest table of the connected database next to every other database too. The others now show `-`.
- Fixed: For a role without `pg_read_all_stats`, `activity` and `pool-stats` left out the sessions of all other roles without a word, so a nearly full server showed one connection. `activity` now lists them with an `unknown` state and age, and `pool-stats` counts them in the total and the headroom. Both say how many are hidden.
- Changed: **A value that the server does not give is now `null` in JSON, where it was `0`**: in `wal-stats`, `buffers_backend` and `buffers_backend_fsync` from PostgreSQL 17 on, the WAL times with `track_wal_io_timing` off, `oldest_table_age` of another database, and the lag of a standby that has not reported it. In `activity`, `query_age_ms` of a hidden session. In `growth`, `toast_bytes` of a table rewritten during the audit. The tables show `unknown`, `-` or `?`.
- Fixed: `query --format json` and `ndjson` lost a column when two had the same name, such as the two `id` columns of a join. **Such a result is now refused with exit `2`**, and the message names the columns and suggests `AS`. The JSON copies and exports of the Results pane refuse it too. A result with unique names is written as before.
- Fixed: `ignatius analytics --format parquet` wrote the first 10,000 rows of a larger result and said nothing. **It now writes no file and exits with `9`** when `max-buffered-rows` does not hold every row. `analytics` also refuses SQL that returns more than one result set, where it read only the first.
- Fixed: Paging a sorted table skipped rows and repeated others, in the data browser (`Ctrl+K _`) and in `ignatius browse --sort --after`. Every row is now on exactly one page, with `NULL`, equal values, descending order and composite keys. With `--sort`, `--after` still takes only the key, and refuses one that is not in the table.
- Fixed: `ignatius browse` and the data browser failed on a view. They now show its first page and say that paging needs a primary key.
- Fixed: `index-advisor` and its screen suggested dropping indexes that are needed. It now never lists one that enforces something, and compares the condition, `INCLUDE` columns, operator class, collation, sort order and access method before it calls an index redundant.
- Fixed: `index-advisor` called wide indexes bloated right after they were built. It now estimates from the measured column widths, and says how many indexes it cannot estimate. It also reported foreign keys on mixed-case columns, on partitioned tables and with their columns in another order as not indexed.
- Fixed: `profile-queries --limit` took that many statements in no order and then sorted them, so the slowest could be missing. PostgreSQL now chooses them, after `--min-calls`.
- Security: The e-mail rule of `mask-rules` left some values as they were, such as addresses with one character before the `@` and text around an address. No value passes through now. **An address with three characters or fewer before the `@` now shows none of them.** Views you made earlier with the old rule need to be created again.
- Fixed: `mask-rules` said `No sensitive PII columns detected` to a role without rights on the tables, and for a schema that does not exist. It now finds the columns whatever the rights, and refuses an unknown schema. It also finds names such as `emails` and `phonenumber`.
- Fixed: The statement that `c` and `x` on the server activity screen (`Ctrl+K j`) prepare could reach another session or a later statement, because it named only the PID. It now also checks when the session began, and to cancel, when the statement began.
- Changed: **A statement that calls `pg_terminate_backend` now asks first on a production connection**, and `ignatius query` refuses it there without `--allow-write`.
- Fixed: `wal-stats` showed the time since a standby last reported as its lag, which grew on an idle standby. It now shows the replay lag that PostgreSQL measures.
- Fixed: When a query behind `index-advisor`, `wal-stats` or `pool-stats` failed, that part was empty or zero, and `pool-stats` made up a limit of 100 connections. It now says `Not available` and why. In JSON the part is `null`, and `not_available` gives the reason.
- Fixed: `ignatius maintain` said that maintenance completed when PostgreSQL had skipped the table. **It now exits with `7`** when a table you named was skipped, and says so when the whole database was maintained in part.
- New: `ignatius query` shows what the server says, such as `NOTICE` and `WARNING`, on stderr as `psql` does. Standard output is unchanged. With `--format json` the messages are in the status object on stderr.
- Fixed: Ignatius could end the open transaction of the user. After a statement that returns rows it looked up the column types with a request of its own, and when that failed, for example because the statement had changed `search_path`, PostgreSQL rolled the transaction back. In an open transaction it now takes the types from the answer itself. A type that is not built in, such as an enum, then shows no name in the column header. When the server allows no second connection, the screens that read from it use the connection of the user. They now refuse to while a transaction is open there, except the activity list and the schema snapshot, which read only the catalogue.
- Fixed: SQL that creates a function or procedure with a `BEGIN ATOMIC` body failed in `query`, plain mode and the editor, because it was split at the semicolons inside the body. It is now one statement.
- Fixed: The import wizard (`Ctrl+K <`) previewed a file with its own delimiter and then imported it with a comma, so a file with semicolons, tabs or pipes failed. It now imports as it previewed. It also imports into the schema of the selected table, where it always took `public`. **With no table selected it does not open and says so**: before, it offered the name of the selected schema, or `orders`, as the table.
- Fixed: `--output` with `--force` moved the finished file over whatever had that name, so `--output /dev/null --force` as an administrator replaced the device, and a link was replaced instead of the file behind it. **A link, a directory, a device or a pipe is now refused**. This holds for `query`, `export`, `backup`, `docs`, `lint` and every report that is moved into place when it is complete. `index-advisor`, `listen`, `maintain progress`, `mask-rules`, `pool-stats`, `profile-queries`, `profile-routine`, `run-routine`, `seed`, `sync` and `wal-stats` write straight to the path, so with `--force` they write to a device or through a link and replace neither.
- Changed: **`ignatius notify` on a production target now needs `--allow-write`**, as a typed `NOTIFY` in `query` does. Without it nothing is sent and the exit code is `2`. In the workbench, `n` on the maintenance screen (`Ctrl+K >`) sends nothing on a production connection and points to the editor, which asks first.
- Changed: `mask-rules --format sql` now makes each view in the schema of its table, for example `"sales"."masked_customers"`. Before, the view had no schema, so of two tables with one name in two schemas only the last kept its view. **If your tables are not in the first schema of the `search_path`, the views move**: grant access to the new ones and drop the old ones.
- Fixed: A routine with a `VARIADIC` parameter could never be called. Its value is the whole array, such as `{1,2}`.
- Fixed: A routine could not be called when a parameter had no name and a type of several words, such as `f(double precision)`, or a quoted name holding a space, a comma or a parenthesis. The runner, `run-routine` and `profile-routine` now read parameters from the catalog. `run-routine -a MyArg=5` reaches a parameter declared `"MyArg"`, and `-a '"MyArg"=5'` still does.
- Changed: A routine whose parameter type depends on the call, such as `anyelement`, is refused before anything is sent when PostgreSQL could not tell which type a value has. The runner says so on the arguments tab, and `run-routine` exits with `2`. A default that settles the type lets the call run.
- Fixed: `ignatius run-routine` ignored an argument that no parameter takes, so with `-a typo=5` the routine ran with a default or `NULL` in its place, and with `--rollback false` it kept what that wrote. Such an argument is now refused with exit `2` before the routine is called, and the message lists the arguments the routine takes. **This also refuses calls that ran before:** a name in the wrong case, a position past the last input parameter, a value for an `OUT` parameter or a `RETURNS TABLE` column, and two values for one parameter.
- Fixed: A routine call could run another overload than the one chosen, report success, and keep its changes with `--rollback false`. For `f(anycompatible)` PostgreSQL ran `f(text)`, and for a procedure with an `OUT` parameter it could run the one with `INOUT`. The runner, `run-routine` and `profile-routine` now find out first which routine the call would run. If it is another one, nothing runs, the message names it, and `run-routine` exits with `2`. When only the server can tell, asking it adds two `parse tree` entries to its log, without your values.
- Fixed: `ignatius maintain`, `ddl`, `run-routine` and `profile-routine` read a quoted name the way PostgreSQL does, so `'"my.schema".orders'` reaches its own object. Maintenance split it at the first dot and failed, and the other three rejected every quoted name, even `'"public"."orders"'`. A malformed quoted name, or one with an empty part, is now refused with exit `2` before connecting, and maintenance in the workbench refuses it too. Names typed without quotes keep their meaning.
- Fixed: `ignatius import` and `ignatius export` offered `--format jsonl` and `--format sql` but treated both as CSV. An import could report success after storing damaged rows or none at all, and an export wrote CSV. Both formats are now refused before anything is sent, with the command to use instead. If you imported data with either, check it.
- Fixed: `ignatius export` took its argument for a query only when it began with `select` or `with` in one case, so `Select ...`, `(SELECT ...)`, `TABLE t`, `VALUES ...` and a query behind or before a comment failed. A table named like `withdrawals` failed too, as did a quoted name without a schema. All of these now work. A query with an unclosed quote, or more than one statement, is refused before connecting. To export a table whose name reads as a query, such as `"table list"`, quote it.
- Changed: TSV files now have a header by default, as `--help` always said. `ignatius import --format tsv` stored the header line as a data row; it now skips the first line and says so. `ignatius export --format tsv` left the header out; it now writes one, which needs PostgreSQL 15 or later. **If your TSV files have no header, or your scripts expect none, add `--no-header`.** Without it an import skips the first row.
- Security: `ignatius export` ran a `WITH` query that changes data on a production-classified target without asking. It is now refused before connecting unless `--allow-write` is given, as `ignatius query` already does. **A script that relies on such an export needs `--allow-write`.** Like that check it reads keywords and is advisory: a read whose `WITH` text uses a word such as `update` is refused too, and a function that writes is not noticed.
- Changed: On a production-classified target, `ignatius query` and `ignatius export` suggested `--read-only` and then refused it. It now lets one data statement run, such as a `WITH` query the keyword check mistakes for a write, and PostgreSQL refuses any write. **With `--read-only`, or a profile that sets `read_only`, a single `DELETE` or other write is now sent to the server and fails there with exit `7`, not before connecting with exit `2`.** Scripts, `DO`, `CALL` and maintenance commands still need `--allow-write`, because they can change a server from a read-only session. `ignatius bench` no longer suggests it.
- Security: Through a proxy that pools by transaction, such as PgBouncer, `ignatius query --read-only` and `ignatius export --read-only` could run a write, also on a production-classified target, because the read-only setting and the statement could reach different server sessions. A single data statement now runs in a read-only transaction of its own, so PostgreSQL refuses the write there too. **Through a proxy that pools by statement, such a command now fails, because it allows no transactions.**
- Security: Behind a proxy that pools by transaction, such as PgBouncer, Ignatius left its session settings for other clients. Opening the client was enough: another client's writes could then fail with SQLSTATE `25006`, and its statements were cancelled after 30 seconds. Ignatius now leaves a shared server session as it found it. A single data statement in `query` and `export` gets its settings in a transaction of its own. **When the client, a script or another command is asked for `--read-only`, a time limit or a search path that the proxy cannot keep, it now stops with exit `4` before anything runs, also when a profile or the configuration asks.** Direct connections and pools in session mode work as before. PgBouncer 1.26 or later keeps read-only for each client, so `--read-only` works there ([connection poolers](docs/support/compatibility.md#connection-poolers)).
- Known limitations: Behind such a proxy, a `SET` that you type can still reach other clients. PgBouncer keeps no time limit apart, in any version tried.
- Security: Behind such a proxy, a setting changed in the running client reached other clients too, among them read-only, the time limits, the search path, the isolation level, the planner settings and `set-session-role`, which left them with another role. Such a change or reset is now refused before anything is sent, and the message says how to set it for one transaction. **`ignatius listen`, `ignatius migrate apply` and the test of a hypothetical index are refused there as well, the two commands with exit `4`, because a subscription, a lock and such an index also stay on the shared session.** What the proxy keeps for each client can still be changed. Direct connections and pools in session mode work as before.
- Fixed: On Linux and macOS, a key pressed at the moment the terminal was resized could be ignored until the next key was pressed. It now takes effect at once.
- Fixed: `ignatius maintain reindex --database` always failed with a syntax error. It now names the connected database, as the server reports it.
- Fixed: `ignatius listen` crashed with exit `101` right after it subscribed, on every run since it was added. It now waits for the timeout and reports what arrived. `Ctrl+C` ends the wait early, keeps what arrived and exits `8`. If the connection is lost or stops answering, it writes what arrived, says that notifications may be missing and exits `4`. The table escapes control characters in a payload; `jsonl` and `plain` give it exactly.
- Known limitations: `ignatius listen` keeps only the newest 500 notifications and does not say when it dropped older ones. It shows nothing until the wait ends.
- Fixed: `COPY` with a `\N` NULL marker, the column whitespace check and the email mask expression kept their backslashes only with `standard_conforming_strings` on.
- Fixed: With `extra_float_digits` below 1 the server sends rounded floats, and `insert-row-update-sql` and `insert-row-upsert-sql` could draft them back over stored values, or `insert-row-delete-sql` could match another row by a rounded float key. These drafts, and the new `copy-table-upsert-sql`, are now refused; reset the setting and run the query again. The draft defect predates the M122 to M126 milestones.
- Fixed: A result from a table or column named by a keyword, such as `SELECT * FROM public.order`, `o.group` or `total AS from`, can now be edited from the Results Grid, and generated `INSERT`, `COPY` and keyed row drafts name its real table and columns. Before, cell editing was unavailable and drafts were refused or used the `"table_name"` placeholder.
- Fixed: The reviewed result-cell `UPDATE` is refused when a primary-key column is float-based and the result was received with `extra_float_digits` below 1. The rounded key could match, and update, a different row. This predates the M122 to M126 milestones.
- Fixed: Data Browser `UPDATE` and `DELETE` drafts are refused for a page read on the session connection with `extra_float_digits` below 1, when the key or the written cell is float-based. This predates the M122 to M126 milestones.
- Fixed: A refused copy now gives its real reason. Copying the values of a column that is all NULL said to focus a text cell, and a table, row, statement or plan copy over the 1 MiB limit reported an invented size of 1048577 bytes. The size is now shown only for a single cell, where it is measured.
- New: Results Grid exports for a keyed `INSERT ... ON CONFLICT` upsert (`copy-table-upsert-sql`, cursor column is the key), a `VALUES` CTE typed by the server column types (`copy-table-typed-values-cte`) and a `CREATE TABLE` of the result shape (`copy-table-create-table-sql`) in [172](specs/172-results-table-upsert-typed-values-cte-and-create-table-exports/spec.md). All three go through the opt-in OSC 52 review and run nothing. The upsert and `CREATE TABLE` name source columns, never result aliases, of a known source table.
- New: Object Tree block sample `SELECT` (`object-select-sample`), indexes that use a column (`object-column-indexes`), visibility map estimate (`object-table-visibility-map`) and rows-per-day buckets (`object-column-time-buckets`) SQL builders in [171](specs/171-object-select-sample-column-indexes-visibility-map-and-column-time-buckets-sql/spec.md). Each inserts one undoable draft and runs nothing. Buckets leave out `infinity` and `-infinity`, and a `date` column is bucketed on the date itself.
- New: Query Plan diagnostic jumps for `EXPLAIN ANALYZE` plans in [170](specs/170-query-plan-heap-fetches-lossy-bitmap-worker-shortfall-and-never-executed-jumps/spec.md): heap fetches (`plan-jump-heap-fetches`), lossy bitmap heap blocks (`plan-jump-lossy-bitmap`), fewer workers launched than planned (`plan-jump-worker-shortfall`) and never-executed nodes (`plan-jump-never-executed`), with matching flags and counts in plan exports. Lossy blocks reported per parallel worker are counted. An empty result on a truncated plan says that only retained nodes were searched.
- New: Live PostgreSQL session `DateStyle` input order (`set-datestyle-order`, output stays ISO), `max_parallel_maintenance_workers` (`set-parallel-maintenance-workers`), `effective_io_concurrency` (`set-effective-io-concurrency`) and `vacuum_cost_delay` (`set-vacuum-cost-delay`) controls in [169](specs/169-live-session-datestyle-order-parallel-maintenance-workers-io-concurrency-and-vacuum-cost-delay-controls/spec.md).
- Fixed: Session-setting controls (`set-search-path`, timeouts, TimeZone, `application_name`, `ROLE`, `work_mem` and the planner and output settings) are refused while a transaction is open. PostgreSQL reverts such a change on `ROLLBACK` or `ROLLBACK TO SAVEPOINT`, so **Connection details** could show a value the server no longer had; use `SET LOCAL` in the editor for a transaction-scoped value. A connection chosen from the picker is now shown in autocommit straight away, not as an unknown transaction state.
- Security: A `--` comment now ends at a carriage return as well as a line feed, as PostgreSQL reads it, so a write after a lone carriage return can no longer be hidden from the statement guard. A parenthesised data-modifying `WITH` is also refused by the read query wraps.
- Fixed: Transaction wrap, duplicate statement, copy statement and the clause-removing toggles no longer move a `;` or other text onto a trailing `--` comment.
- Known limitations: With `standard_conforming_strings` off, sending still splits statements as if it were on, and highlighting, formatting, outline, caret mapping and statement-at-cursor still assume it on.
- Security: Some statements could be classified as reads, or split as one statement, while PostgreSQL ran a write inside them: a quote after a word ending in `e` (such as `name'\'`) was read as an `E'...'` escape string, the continued lines of an escape string were not, `--` or `/*` inside a quoted string hid the rest of a `WITH` statement, and a comment used as the only separator (`DELETE/**/FROM`) joined two words. The same lexing let a browse filter close its wrapping parentheses and could make a generated `DELETE` name the wrong table.
- Fixed: The row-JSON, JSON aggregate, pretty JSON, distinct count, result checksum and duplicate row wraps read whole rows (`sub.*`), so a column named `sub` no longer replaces the row and gives wrong results.
- Fixed: Generated `COPY ... FROM STDIN;` and `INSERT` statements (`copy-row-copy-stdin`, `copy-table-copy-stdin`, `copy-table-insert-sql`, `insert-row-sql`) and keyed row drafts (`insert-row-update-sql`, `insert-row-delete-sql`, `insert-row-upsert-sql`) name the source table's columns instead of result aliases, which could load values into swapped columns, change or delete the wrong rows, or name columns that do not exist. A column that is not one plain column of that table, or that would be named twice, is now refused.
- Fixed: The column NULL profile (`wrap-statement-in-column-nulls`) keeps duplicate column names separate and in column order, works when a column is named `sub`, labels the count of SQL NULL and JSON `null` as `null_or_json_null_count`, and refuses a data-modifying `WITH`.
- Fixed: The other query wraps that read rows (count, subquery, temporary table and view, CTE, cursor and the rest of that family) also refuse a data-modifying `WITH`. `PREPARE` and `EXPLAIN` wraps still accept it.
- Fixed: The row-lock toggles (`FOR UPDATE`, `FOR SHARE`, `FOR NO KEY UPDATE`, `FOR KEY SHARE`, `NOWAIT`, `SKIP LOCKED`) and the `UNION`, `INTERSECT` and `EXCEPT` `ALL` toggles refuse a `WITH` whose CTE body modifies data, and no longer refuse a read-only `WITH` because it already ends in `FOR UPDATE` or uses a name such as `update`. These toggles and the query wraps that read rows also see a write placed after a `SEARCH` or `CYCLE` clause, which the wraps used to accept.
- New: Statement DDL safety toggles in [168](specs/168-statement-concurrently-not-valid-if-exists-and-if-not-exists-toggles/spec.md): `CONCURRENTLY` on `CREATE INDEX`, `DROP INDEX`, `REINDEX` and `REFRESH MATERIALIZED VIEW` (`toggle-statement-concurrently`), `NOT VALID` on `ALTER TABLE ... ADD` `CHECK` or `FOREIGN KEY` (`toggle-statement-not-valid`), `IF EXISTS` on `DROP` (`toggle-statement-if-exists`) and `IF NOT EXISTS` on `CREATE` (`toggle-statement-if-not-exists`). Each is one undoable text edit that runs nothing and refuses other statement shapes.
- Known limitations: The DDL toggles do not know the transaction state (concurrent `CREATE INDEX`, `DROP INDEX` and `REINDEX` fail inside a transaction block), whether a table is partitioned, or whether a materialized view has the unique index a concurrent refresh needs. `NOT VALID` leaves existing rows unchecked, and `IF NOT EXISTS` keeps an existing object without comparing its definition.
- New: Results Grid case-insensitive prefix & suffix `ILIKE` cell predicates (`insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`), single-row `COPY ... FROM STDIN;` export (`copy-row-copy-stdin`), and bounded multi-row `COPY ... FROM STDIN;` export (`copy-table-copy-stdin`) in [167](specs/167-results-cell-iprefix-isuffix-and-copy-stdin-export/spec.md).
- New: Object Tree `EXCLUDE` constraints audit (`object-table-exclusion-constraints`), generated & identity columns audit (`object-table-generated-columns`), partial & expression indexes audit (`object-table-partial-indexes`), and 3-char column prefix frequency distribution (`object-column-prefix-distribution`) SQL builders in [166](specs/166-object-exclusion-constraints-generated-columns-partial-indexes-and-column-prefix-distribution-sql/spec.md).
- New: Query Plan Anti Join (`plan-jump-anti-join`, matching `Anti` / `Right Anti`), Semi Join (`plan-jump-semi-join`, matching `Semi` / `Right Semi`), and Outer Join (`plan-jump-outer-join`, matching `Left` / `Right` / `Full`) depth-first jumps retaining `Join Type` in `DISPLAY_FACTS`, plus sanitized bounded indented ASCII tree export (`copy-plan-tree`, `render_tree`, `CopyKind::PlanTree`) in [165](specs/165-query-plan-anti-semi-outer-join-jumps-and-tree-copy/spec.md).
- New: Live PostgreSQL session `client_min_messages` (`set-client-min-messages`), `quote_all_identifiers` (`set-quote-all-identifiers`), `check_function_bodies` (`set-check-function-bodies`), and `row_security` (`set-row-security`) controls with enum/boolean validation, palette prefill, Connection details rows (`Client msgs`, `Quote idents`, `Check fn bodies`, `Row security`), disconnect reset, and live round-trip coverage in [164](specs/164-live-session-client-min-messages-quote-idents-check-fn-bodies-and-row-security-controls/spec.md).
- New: Statement `EXPLAIN (BUFFERS)` wrapping (`wrap-statement-in-explain-buffers`), per-column `NULL` vs non-`NULL` profile wrapping (`wrap-statement-in-column-nulls`), top-level `INTERSECT` / `INTERSECT ALL` toggling (`toggle-statement-intersect-all`), and top-level `EXCEPT` / `EXCEPT ALL` toggling (`toggle-statement-except-all`) in [163](specs/163-statement-explain-buffers-column-nulls-intersect-all-and-except-all-ops/spec.md).
- New: Results Grid case-sensitive prefix & suffix `LIKE` cell predicates (`insert-cell-prefix-clause`, `insert-cell-suffix-clause`), single-row `psql \x` expanded export (`copy-row-psql-expanded`), and bounded multi-row `psql \x` expanded export (`copy-table-psql-expanded`) in [162](specs/162-results-cell-prefix-suffix-and-psql-expanded-export/spec.md).
- New: Object Tree table `CHECK` constraints audit (`object-table-check-constraints`), insert/update/delete DML activity & maintenance counters (`object-table-dml-activity`), per-column collation provider & determinism audit (`object-table-column-collations`), and longest non-null column values audit (`object-column-top-lengths`) SQL builders in [161](specs/161-object-check-constraints-dml-activity-column-collations-and-column-top-lengths-sql/spec.md).
- New: Query Plan `Index Only Scan` (`plan-jump-index-only-scan`, retaining `Heap Fetches` in `DISPLAY_FACTS`), `Gather` / `Gather Merge` (`plan-jump-gather`, retaining `Single Copy` in `DISPLAY_FACTS`), and `Merge Append` (`plan-jump-merge-append`) depth-first jumps plus sanitized bounded fixed-width ASCII box table export (`copy-plan-ascii`, `render_ascii`, `CopyKind::PlanAscii`) in [160](specs/160-query-plan-index-only-scan-gather-merge-append-jumps-and-ascii-copy/spec.md).
- New: Live PostgreSQL session `synchronous_commit` (`set-synchronous-commit`), `bytea_output` (`set-bytea-output`), `intervalstyle` (`set-intervalstyle`), and `extra_float_digits` (`set-extra-float-digits`) controls with enum/integer validation, palette prefill, Connection details rows (`Sync commit`, `Bytea output`, `Interval style`, `Float digits`), disconnect reset, and live round-trip coverage in [159](specs/159-live-session-synchronous-commit-bytea-output-intervalstyle-and-extra-float-digits-controls/spec.md).
- New: Statement `EXPLAIN (SUMMARY ON)` wrapping (`wrap-statement-in-explain-summary`), `EXPLAIN (SETTINGS ON)` wrapping (`wrap-statement-in-explain-settings`), `EXPLAIN (VERBOSE)` wrapping (`wrap-statement-in-explain-verbose`), and `SKIP LOCKED` row-lock modifier toggling (`toggle-statement-skip-locked`) in [158](specs/158-statement-explain-summary-settings-verbose-and-skip-locked-ops/spec.md).
- New: Results Grid case-sensitive `LIKE` / `NOT LIKE` cell predicates (`insert-cell-like-clause`, `insert-cell-not-like-clause`), single-row vertical ASCII box export (`copy-row-ascii`), and bounded classic `psql` aligned table export (`copy-table-psql`) in [157](specs/157-results-cell-like-not-like-row-ascii-box-and-table-psql-export/spec.md).
- New: Object Tree `NOT VALID` constraints audit (`object-table-not-valid-constraints`), disabled/replica/always trigger audit (`object-table-disabled-triggers`), sequential vs index scan ratio (`object-table-seq-vs-idx-scans`), and least-frequent column values (`object-column-rare-values`) SQL builders in [156](specs/156-object-not-valid-constraints-disabled-triggers-seq-vs-idx-scans-and-column-rare-values-sql/spec.md).
- New: Query Plan `Memoize` (`plan-jump-memoize`, retaining `Cache Overflows` in `DISPLAY_FACTS`), `Incremental Sort` (`plan-jump-incremental-sort`, retaining `Presorted Key` in `DISPLAY_FACTS`), and `SubPlan` / `InitPlan` (`plan-jump-subplan`) depth-first jumps plus sanitized bounded HTML `<table>` export (`copy-plan-html`, `render_html`, `CopyKind::PlanHtml`) in [155](specs/155-plan-memoize-incremental-sort-subplan-jumps-and-html-copy/spec.md).
- New: Live PostgreSQL session planner `jit_expressions` (`set-jit-expressions`), `jit_tuple_deforming` (`set-jit-tuple-deforming`), `geqo_selection_bias` (`set-geqo-selection-bias`), and `geqo_seed` (`set-geqo-seed`) controls with bounded parsing, palette prefill, Connection details display, disconnect reset, and live round-trip coverage in [154](specs/154-live-session-jit-expressions-tuple-deforming-geqo-selection-bias-and-seed-controls/spec.md).
- New: Statement `EXPLAIN (FORMAT YAML)` wrapping (`wrap-statement-in-explain-yaml`), `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` wrapping (`wrap-statement-in-explain-no-timing`), `EXPLAIN (FORMAT XML)` wrapping (`wrap-statement-in-explain-xml`), and `NOWAIT` row-lock modifier toggling (`toggle-statement-nowait`) in [153](specs/153-statement-explain-yaml-no-timing-explain-xml-and-nowait-ops/spec.md).
- New: Results Grid `>` and `<` cell range predicates (`insert-cell-gt-clause`, `insert-cell-lt-clause`), single-row escaped SQL `VALUES (...)` tuple export (`copy-row-sql-values`), and bounded plain ASCII box table export (`copy-table-ascii`) in [152](specs/152-results-cell-gt-lt-row-sql-values-and-table-ascii-box/spec.md).
- New: Object Tree invalid/unready/dead index audit (`object-table-invalid-indexes`), HOT update ratio & fillfactor inspection (`object-table-hot-updates`), per-column TOAST storage & compression audit (`object-table-column-storage`), and column non-ASCII / control-character audit (`object-column-non-ascii`) SQL builders in [151](specs/151-object-invalid-indexes-hot-updates-column-storage-and-column-non-ascii-sql/spec.md).
- New: Query Plan `Sample Scan` (`plan-jump-sample-scan`, retaining `Sampling Method` in `DISPLAY_FACTS`), `Table Function Scan` (`plan-jump-table-function`, retaining `Table Function Name` in `DISPLAY_FACTS`), and `Group` (`plan-jump-group`) depth-first jumps plus sanitized bounded XML document export (`copy-plan-xml`, `render_xml`, `CopyKind::PlanXml`) in [150](specs/150-plan-sample-scan-table-function-group-jumps-and-xml-copy/spec.md).
- New: Live PostgreSQL session planner `min_parallel_table_scan_size` (`set-min-parallel-table-scan-size`), `min_parallel_index_scan_size` (`set-min-parallel-index-scan-size`), `cursor_tuple_fraction` (`set-cursor-tuple-fraction`), and `geqo_effort` (`set-geqo-effort`) controls with bounded parsing, palette prefill, Connection details display, disconnect reset, and live round-trip coverage in [149](specs/149-live-session-min-parallel-scan-sizes-cursor-fraction-and-geqo-effort-controls/spec.md).
- New: Statement `EXPLAIN (COSTS OFF)` wrapping (`wrap-statement-in-explain-costs-off`), `EXPLAIN (ANALYZE, BUFFERS, WAL)` wrapping (`wrap-statement-in-explain-wal`), first-row `SELECT * FROM (...) AS sub LIMIT 1` wrapping (`wrap-statement-in-first-row`), and top-level `UNION` / `UNION ALL` toggling (`toggle-statement-union-all`) in [148](specs/148-statement-explain-costs-off-explain-wal-first-row-and-union-all-ops/spec.md).
- New: Results Grid `>=` and `<=` cell range predicates (`insert-cell-gte-clause`, `insert-cell-lte-clause`), single-row XML element export (`copy-row-xml`), and bounded XML `<table>` document export (`copy-table-xml`) in [147](specs/147-results-cell-gte-lte-row-xml-and-table-xml/spec.md).
- New: Object Tree per-table XID/multixact freeze age (`object-table-freeze-age`), exact and prefix-covered duplicate valid indexes (`object-table-duplicate-indexes`), unindexed outgoing foreign keys (`object-table-unindexed-fks`), and column NULL vs empty string vs whitespace breakdown (`object-column-empty-vs-null`) SQL builders in [146](specs/146-object-freeze-age-duplicate-indexes-unindexed-fks-and-column-empty-vs-null-sql/spec.md).
- New: Query Plan `ProjectSet` (`plan-jump-project-set`), `Recursive Union` (`plan-jump-recursive-union`), and `WorkTable Scan` (`plan-jump-worktable-scan`) depth-first jumps plus sanitized bounded TOML 1.0 document export (`copy-plan-toml`, `render_toml`, `CopyKind::PlanToml`) in [145](specs/145-plan-project-set-recursive-union-worktable-jumps-and-toml-copy/spec.md).
- New: Live PostgreSQL session planner `cpu_index_tuple_cost` (`set-cpu-index-tuple-cost`), `cpu_operator_cost` (`set-cpu-operator-cost`), `jit_inline_above_cost` (`set-jit-inline-above-cost`), and `jit_optimize_above_cost` (`set-jit-optimize-above-cost`) controls with bounded parsing, palette prefill, Connection details display, disconnect reset, and live round-trip coverage in [144](specs/144-live-session-cpu-index-operator-and-jit-inline-optimize-cost-controls/spec.md).
- New: Statement `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)` wrapping (`wrap-statement-in-explain-analyze-verbose`), random 20-row sample wrapping (`wrap-statement-in-sample-rows`), `SELECT DISTINCT *` deduplication wrapping (`wrap-statement-in-distinct-rows`), and `FOR KEY SHARE` row-lock toggling (`toggle-statement-for-key-share`) in [143](specs/143-statement-explain-analyze-verbose-sample-rows-distinct-rows-and-for-key-share-ops/spec.md).
- New: Results Grid NULL-safe `IS DISTINCT FROM` cell predicates (`insert-cell-is-distinct-clause`), numeric/lexicographical column `NOT BETWEEN` predicates (`insert-column-not-between-clause`), single-row TOML 1.0 documents (`copy-row-toml`), and bounded `[[rows]]` TOML array-of-tables export (`copy-table-toml`) in [142](specs/142-results-cell-is-distinct-column-not-between-row-toml-and-table-toml/spec.md).
- New: Object Tree per-table effective autovacuum/autoanalyze thresholds (`object-table-autovacuum-thresholds`), unused non-unique indexes (`object-table-unused-indexes`), explicit column-level ACL grants (`object-table-column-grants`), and column value-shape pattern profiles (`object-column-pattern-profile`) in [141](specs/141-object-autovacuum-thresholds-unused-indexes-column-grants-and-column-pattern-profile-sql/spec.md).
- New: Query Plan `Values Scan` (`plan-jump-values-scan`), `Unique` (`plan-jump-unique`), and `Result` (`plan-jump-result`, retaining `One-Time Filter` in `DISPLAY_FACTS`) depth-first jumps plus sanitized bounded Graphviz DOT `digraph plan` export (`copy-plan-dot`, `render_dot`, `CopyKind::PlanDot`) in [140](specs/140-plan-values-scan-unique-result-jumps-and-dot-copy/spec.md).
- New: Live session `cpu_tuple_cost` (`0.0..=100.0`), `parallel_setup_cost` (`0.0..=1000000.0`), `parallel_tuple_cost` (`0.0..=100.0`), and `jit_above_cost` (`-1` or `0.0..=10000000.0`) controls (`set-cpu-tuple-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, `set-jit-above-cost`) with `-0.0` normalization, conditional **Connection details** rows, and disconnect cleanup in [139](specs/139-live-session-cpu-tuple-parallel-costs-and-jit-above-cost-controls/spec.md).
- New: Statement `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)` wrapping (`wrap-statement-in-explain-verbose-settings`), duplicate-row grouping wrapping (`wrap-statement-in-duplicate-rows`), transaction-scoped `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS` wrapping (`wrap-statement-in-temp-table-drop`), and `FOR NO KEY UPDATE` row-lock toggling (`toggle-statement-for-no-key-update`) in [138](specs/138-statement-explain-verbose-settings-duplicate-rows-temp-drop-and-for-no-key-update-ops/spec.md).
- Fixed: Multi-address DNS connection attempts now preserve more specific `Tls` and `Authentication` failures instead of overwriting them when a trailing resolved IP (such as IPv6 `::1` alongside IPv4 `127.0.0.1`) refuses TCP.
- New: Results Grid NULL-safe `IS NOT DISTINCT FROM` cell predicates (`insert-cell-is-not-distinct-clause`), numeric/lexicographical column `BETWEEN` predicates (`insert-column-between-clause`), vertical single-row HTML tables (`copy-row-html`), and standalone PostgreSQL `VALUES (...), (...)` tuple export (`copy-table-sql-values`) in [137](specs/137-results-cell-is-not-distinct-column-between-row-html-and-table-sql-values/spec.md).
- New: Object Tree replica identity/RLS metadata (`object-table-replica-identity`), column defaults/identity/generated expressions (`object-table-column-defaults`), heap bloat & dead-tuple ratio estimates (`object-table-bloat-estimate`), and column cardinality/selectivity audits (`object-column-cardinality`) in [136](specs/136-object-replica-identity-defaults-bloat-and-column-cardinality-sql/spec.md).
- New: Query Plan `Subquery Scan` (`plan-jump-subquery-scan`), `SetOp` (`plan-jump-setop`, retaining `Command` in `DISPLAY_FACTS`), and `LockRows` (`plan-jump-lock-rows`) depth-first jumps plus sanitized bounded Mermaid `flowchart TD` export (`copy-plan-mermaid`, `render_mermaid`, `CopyKind::PlanMermaid`) in [135](specs/135-plan-subquery-setop-lock-rows-jumps-and-mermaid-copy/spec.md).
- New: Live session `plan_cache_mode` (`auto`/`force_generic_plan`/`force_custom_plan`), `constraint_exclusion` (`partition`/`on`/`off`), `parallel_leader_participation` (`on`/`off`), and `hash_mem_multiplier` (`1.0..=1000.0`) controls (`set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, `set-hash-mem-multiplier`) with conditional **Connection details** rows and disconnect reset in [134](specs/134-live-session-plan-cache-hash-mem-parallel-leader-and-constraint-exclusion-controls/spec.md).
- New: Statement `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` wrapping (`wrap-statement-in-explain-analyze-json`), deterministic PG 18.7 result MD5 checksum wrapping (`wrap-statement-in-result-checksum`), transactional `DECLARE ignatius_cur CURSOR FOR ...; FETCH ALL; CLOSE; ROLLBACK;` wrapping (`wrap-statement-in-declare-cursor`), and `FOR SHARE` row-lock toggling (`toggle-statement-for-share`) in [133](specs/133-statement-explain-analyze-json-result-checksum-cursor-and-for-share-ops/spec.md).
- New: Results Grid negated `NOT ILIKE` cell predicates, deduplicated column
  `WITH vals("col") AS (VALUES ...)` CTE queries, HTML-escaped `<table>`
  export with `<em>NULL</em>` cells, and deduplicated column Markdown bulleted
  list copy (`insert-cell-not-ilike-clause`, `insert-column-values-cte`,
  `copy-table-html`, `copy-column-markdown-list`) in `src/query/copy_sql.rs`,
  `src/app/`, `src/ui/keymap.rs`, and `src/ui/review.rs`, escaping LIKE
  wildcards and HTML entities cleanly, enforcing 1 MiB bounds, and drafting SQL
  into the active editor as one undoable edit (`132`).
- New: Object Tree `pg_inherits` table inheritance hierarchy, `pg_description`
  relation/column comments, `pg_depend`/`pg_rewrite` referencing views and
  materialized views, and column case-only string collision audit SQL builders
  (`object-table-inheritance`, `object-table-comments`,
  `object-table-referencing-views`, `object-column-case-conflicts`) in
  `src/query/object_sql.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  drafting quoted/escaped non-executing PostgreSQL catalog and data quality
  queries into the active editor as one undoable edit (`131`).
- New: Query Plan `Tid Scan` / `Tid Range Scan`, `WindowAgg`, and multi-loop
  (`Actual Loops > 1`) depth-first node jumps (`plan-jump-tid-scan`,
  `plan-jump-window`, `plan-jump-multi-loop`) plus opt-in OSC 52 bounded NDJSON
  export (`copy-plan-ndjson`) and `Run Condition` / `TID Cond` fact retention
  in `src/query/plan.rs`, `src/app/plan.rs`, `src/app/`, `src/ui/review.rs`,
  and `src/ui/keymap.rs` (`130`).
- New: Live session `enable_tidscan`, `enable_async_append`, `geqo`, and
  `default_statistics_target` (`1..=10000`) planner controls
  (`set-enable-tidscan`, `set-enable-async-append`, `set-geqo`,
  `set-default-statistics-target`) in `src/connection/target.rs`, `src/app/`,
  and `src/ui/`, applying parameterized `pg_catalog.set_config(...)` or
  `RESET` with `SHOW` read-back under `user_sql_gate` and conditional `TID scan`,
  `Async append`, `GEQO`, and `Stats target` rows in **Connection details**
  (`129`).
- New: Statement-level `EXPLAIN (ANALYZE, BUFFERS)` wrap, `to_jsonb(sub.*) AS
  row_json` wrap, `count(DISTINCT sub.*)` + `count(*)` wrap, and composable
  `OFFSET 100` toggle (`wrap-statement-in-explain-analyze-buffers`,
  `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`,
  `toggle-statement-offset`) in `src/query/statement_ops.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, operating offline on only
  the active statement under the cursor as one undoable edit (`128`).
- New: Results Grid case-insensitive `ILIKE` cell predicates, deduplicated
  column `unnest(ARRAY[...])` CTE queries, bounded columnar JSON object export,
  and deduplicated column SQL literals copy (`insert-cell-ilike-clause`,
  `insert-column-unnest-cte`, `copy-table-columnar-json`,
  `copy-column-sql-literals`) in `src/query/copy_sql.rs`, `src/app/`,
  `src/ui/keymap.rs`, and `src/ui/review.rs`, escaping LIKE wildcards safely,
  preserving JSON `null` slots, enforcing 1 MiB bounds, and drafting SQL into
  the active editor as one undoable edit (`127`).
- New: Object Tree logical replication publications, extended planner
  statistics, per-index buffer I/O hit ratios, and column leading/trailing
  whitespace and non-ASCII check SQL builders
  (`object-table-publications`, `object-table-extended-stats`,
  `object-table-index-io`, `object-column-whitespace-check`) in
  `src/query/object_sql.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  drafting quoted/escaped non-executing PostgreSQL catalog and data quality
  queries into the active editor as one undoable edit (`126`).
- New: Query Plan `Limit`, `ModifyTable` / `LockRows`, and `Function Scan` /
  `Values Scan` / `ProjectSet` node jumps plus opt-in OSC 52 bounded YAML 1.2
  plan export (`plan-jump-limit`, `plan-jump-modify-table`,
  `plan-jump-function-scan`, `copy-plan-yaml`) in `src/query/plan.rs`,
  `src/app/plan.rs`, `src/ui/review.rs`, and `src/app/update.rs`, retaining
  `Operation` and `Conflict Resolution` facts in `DISPLAY_FACTS`, sharing
  `begin_copy_plan_document` across delimited/YAML exports, and routing
  sanitized YAML export through confirmation review (`125`).
- New: Live PostgreSQL session parallel append, partitionwise join,
  partitionwise aggregate, and `geqo_threshold` controls
  (`set-enable-parallel-append`, `set-enable-partitionwise-join`,
  `set-enable-partitionwise-aggregate`, `set-geqo-threshold`) extending
  `SessionPlannerGuc` with bounded `geqo_threshold` validation (`2..=1000` via
  `parse_geqo_threshold_input`), parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, and conditional `Parallel append`, `Partitionwise join`,
  `Partitionwise agg`, and `GEQO threshold` rows inside **Connection details**
  (`124`).
- New: Statement-level `NOT EXISTS (...) AS is_empty` wrap,
  `jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb))` wrap,
  `EXPLAIN (FORMAT JSON)` wrap, and SQL-standard `FETCH FIRST 100 ROWS ONLY`
  toggle (`wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`,
  `wrap-statement-in-explain-json`, `toggle-statement-fetch-first`) in
  `src/query/statement_ops.rs`, `src/app/discovery.rs`, and
  `src/app/update.rs`, operating offline on only the active statement under
  the cursor as one undoable edit (`123`).
- New: Results Grid `<> ALL(ARRAY[...])` column exclusion and negated cell
  `WHERE` (`<>` / `IS NOT NULL`) predicate drafts plus opt-in OSC 52
  visible-table YAML 1.2 sequence and row-ordered JSON array column copy
  (`insert-column-not-any-clause`, `insert-cell-not-equal-clause`,
  `copy-table-yaml`, `copy-column-json-array`) in `src/query/copy_sql.rs`,
  `src/app/`, `src/ui/keymap.rs`, and `src/ui/review.rs`, preserving NULLs
  where appropriate, enforcing 1 MiB bounds, and drafting SQL into the active
  editor as one undoable edit (`122`).
- New: Object Tree rewrite rules, owned/identity sequences, dependent
  views/relations, and discrete column percentile (`p05`..`p99`) SQL builders
  (`object-table-rules`, `object-table-sequences`, `object-table-dependencies`,
  `object-column-percentiles`) in `src/query/object_sql.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, drafting quoted/escaped
  non-executing PostgreSQL catalog and distribution queries into the active
  editor as one undoable edit (`121`).
- New: Query Plan merge join, materialize/memoize, and append/recursive-union
  node jumps plus opt-in OSC 52 bounded TSV plan export (`plan-jump-merge-join`,
  `plan-jump-materialize`, `plan-jump-append`, `copy-plan-tsv`) in
  `src/query/plan.rs`, `src/app/plan.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, retaining `Cache Key`/`Mode`/`Hits`/`Misses`/
  `Evictions` and `Subplans Removed` facts in `DISPLAY_FACTS`, extracting
  shared `node_flags`/`append_node_delimited` helpers for CSV and TSV, and
  routing sanitized TSV export through confirmation review (`120`).
- New: Live PostgreSQL session gather merge, parallel hash, partition pruning,
  and `FROM` collapse limit controls (`set-enable-gathermerge`,
  `set-enable-parallel-hash`, `set-enable-partition-pruning`,
  `set-from-collapse-limit`) extending `SessionPlannerGuc` with bounded
  `from_collapse_limit` validation (`1..=1000` via
  `parse_from_collapse_limit_input`), parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, and conditional `Gather merge`, `Parallel hash`,
  `Partition pruning`, and `From collapse` rows inside **Connection details**
  (`119`).
- New: Statement-level `NOT MATERIALIZED` CTE wrap, `row_number() OVER ()`
  wrap, `PREPARE ignatius_stmt AS` wrap, and `ON CONFLICT DO NOTHING` toggle
  (`wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`,
  `wrap-statement-in-prepare`, `toggle-statement-on-conflict-do-nothing`) in
  `src/query/statement_ops.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  operating offline on only the active statement under the cursor as a single
  undoable edit (`118`).
- New: Results Grid `= ANY(ARRAY[...])` and `NOT IN (...)` column predicate
  drafts plus opt-in OSC 52 visible-table `WITH sample (VALUES ...)` CTE and
  YAML 1.2 row mapping copy (`insert-column-any-clause`,
  `insert-column-not-in-list`, `copy-table-values-cte`, `copy-row-yaml`) in
  `src/query/copy_sql.rs`, `src/ui/review.rs`, and `src/app/update.rs`,
  extracting `collect_distinct_sql_literals` and `insert_column_collection_sql`
  helpers for single-undo column drafts and bounded YAML/CTE confirmation
  review (`117`).
- New: Object Tree index definitions/validity, vacuum/dead-tuple/XID-age status,
  ordered column metadata with defaults/comments, and column text
  length/empty-string stats SQL builders (`object-table-indexes`,
  `object-table-vacuum-status`, `object-table-columns`,
  `object-column-length-stats`) in `src/query/object_sql.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, drafting quoted/escaped
  non-executing PostgreSQL diagnostic queries into the active editor as one
  undoable edit (`116`).
- New: Query Plan CTE/subplan, bitmap scan, and aggregate/window node jumps
  plus opt-in OSC 52 RFC 4180 CSV plan export (`plan-jump-cte`,
  `plan-jump-bitmap-scan`, `plan-jump-aggregate`, `copy-plan-csv`) in
  `src/query/plan.rs`, `src/app/plan.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, retaining `Exact Heap Blocks` and `Lossy Heap Blocks`,
  cycling depth-first with collapsed ancestor expansion, and escaping CSV
  formulas/quotes safely through confirmation review (`115`).
- New: Live PostgreSQL session materialization, memoize, incremental sort, and
  join collapse limit controls (`set-enable-material`, `set-enable-memoize`,
  `set-enable-incremental-sort`, `set-join-collapse-limit`) extending
  `SessionPlannerGuc` with shared bounded integer parsing (`1..=1000` via
  `parse_pg_uint_guc_input` / `parse_join_collapse_limit_input`), parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, and conditional `Materialize`, `Memoize`,
  `Incremental sort`, and `Join collapse` rows inside **Connection details**
  (`114`).
- New: Statement-level `EXISTS` wrap, temporary view wrap, materialized CTE
  wrap, and `FOR UPDATE SKIP LOCKED` toggle (`wrap-statement-in-exists`,
  `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`,
  `toggle-statement-for-update`) in `src/query/statement_ops.rs`,
  `src/app/discovery.rs`, and `src/app/update.rs`, operating offline on only the
  active statement under the cursor as a single undoable edit (`113`).
- New: Results Grid keyed row `DELETE` SQL drafting, `ON CONFLICT` upsert
  SQL drafting, encounter-order deduplicated non-NULL column copy, and
  sanitized two-line row TSV copy (`insert-row-delete-sql`,
  `insert-row-upsert-sql`, `copy-column-distinct-values`, `copy-row-tsv`) in
  `src/query/copy_sql.rs`, `src/ui/review.rs`, and `src/app/update.rs`,
  extracting a shared `insert_row_keyed_sql` helper for single-undo
  non-executing row drafts and routing bounded TSV/distinct-value copies
  through opt-in OSC 52 confirmation review (`112`).
- New: Object Tree outgoing/incoming foreign keys, table options
  (`reloptions`/persistence/replica identity/RLS/tablespace), TOAST storage
  breakdown, and column `min`/`max`/distinct SQL builders
  (`object-table-foreign-keys`, `object-table-options`, `object-table-toast`,
  `object-column-minmax`) in `src/query/object_sql.rs`, `src/app/discovery.rs`,
  and `src/app/update.rs`, drafting quoted/escaped non-executing PostgreSQL
  diagnostic queries into the active editor as one undoable edit (`111`).
- New: Query Plan `Sort`, hash (`Hash`, `Hash Join`, `HashAggregate`), and
  physical/local/temp buffer read node jumps plus structured JSON plan export
  (`plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`, `copy-plan-json`)
  in `src/query/plan.rs`, `src/app/plan.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, retaining `Local Read Blocks` and `Shared Read Blocks`,
  cycling depth-first across matching nodes with collapsed ancestor expansion,
  and routing sanitized bounded JSON reports through opt-in OSC 52
  confirmation review (`110`).
- New: Live PostgreSQL session index-only scan, sort, hash aggregate, and
  sequential page cost controls (`set-enable-indexonlyscan`, `set-enable-sort`,
  `set-enable-hashagg`, `set-seq-page-cost`) extending `SessionPlannerGuc` with
  shared bounded cost parsing (`0.1..=100.0` via `parse_pg_cost_guc_input`),
  parameterized `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW`
  read-back under `user_sql_gate`, and conditional `Index-only scan`, `Sort`,
  `Hash agg`, and `Seq page cost` rows inside **Connection details** (`109`).
- New: Statement-level `DISTINCT` toggle, trailing `RETURNING *` toggle,
  `jsonb_agg(to_jsonb(sub.*))` wrap, and collision-safe PL/pgSQL `DO` block wrap
  (`toggle-statement-distinct`, `toggle-statement-returning`,
  `wrap-statement-in-json-agg`, `wrap-statement-in-do-block`) in
  `src/query/statement_ops.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  operating offline on only the active statement under the cursor as a single
  undoable edit (`108`).
- New: Results Grid bounded NDJSON copy, multi-row `INSERT INTO ... VALUES ...`
  copy, column `ARRAY[...]` literal drafting, and selected-row `UPDATE` SQL
  drafting (`copy-table-ndjson`, `copy-table-insert-sql`,
  `insert-column-array-literal`, `insert-row-update-sql`) in
  `src/query/copy_sql.rs`, `src/ui/review.rs`, and `src/app/update.rs`,
  projecting visible columns/rows through opt-in OSC 52 confirmation review or
  inserting quoted/escaped non-executing PostgreSQL drafts into the active
  editor as one undoable edit (`107`).
- New: Object Tree grants, buffer I/O stats, child partitions, and column
  planner stats SQL builders (`object-table-grants`, `object-table-io-stats`,
  `object-table-partitions`, `object-column-stats`) in
  `src/query/object_sql.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  drafting quoted/escaped `pg_catalog.aclexplode`,
  `pg_catalog.pg_statio_user_tables`, `pg_catalog.pg_inherits`, and
  `pg_catalog.pg_stats` diagnostic queries into the active editor as one
  undoable edit without executing SQL (`106`).
- New: Query Plan `Nested Loop`, index scan, and parallel node jumps plus
  GitHub-flavored Markdown table export (`plan-jump-nested-loop`,
  `plan-jump-index-scan`, `plan-jump-parallel`, `copy-plan-markdown`) in
  `src/query/plan.rs`, `src/app/plan.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, cycling depth-first across `Nested Loop`, index/bitmap
  scans, and `Gather`/`Gather Merge`/`Parallel ...` nodes with collapsed
  ancestor expansion and routing sanitized bounded plan tables through opt-in
  OSC 52 confirmation review (`105`).
- New: Live PostgreSQL session bitmap scan, merge join, `maintenance_work_mem`,
  and `effective_cache_size` controls (`set-enable-bitmapscan`,
  `set-enable-mergejoin`, `set-maintenance-work-mem`,
  `set-effective-cache-size`) extending `SessionPlannerGuc` with bounded
  PostgreSQL memory parsing (`1MB..=64GB` and `1MB..=1024GB` across
  `kB`/`MB`/`GB`), parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, and conditional `Maint work_mem`, `Effective cache`,
  `Bitmap scan`, and `Merge join` rows inside **Connection details** (`104`).
- New: Statement-level `EXPLAIN (ANALYZE, BUFFERS)` toggle, subquery wrap,
  `CREATE TEMP TABLE tmp_result AS` wrap, and isolated statement delete
  (`toggle-statement-explain`, `wrap-statement-in-subquery`,
  `wrap-statement-in-temp-table`, `delete-statement`) in
  `src/query/statement_ops.rs` and `src/app/update.rs`, operating offline on
  only the active statement under the cursor as a single undoable edit (`103`).
- New: Results Grid bounded TSV copy, composite row `WHERE`, PostgreSQL
  `jsonb` row literal, and column `IN (...)` OSC 52 copy (`copy-table-tsv`,
  `insert-row-where-clause`, `insert-row-jsonb-literal`,
  `copy-column-in-list`) in `src/query/copy_sql.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, sanitizing embedded tabs/CR/LF in TSV export, drafting
  visible-column row predicates or `'{"col":...}'::jsonb` literals as one
  undo step without executing SQL, and copying deduplicated `IN (...)` lists
  via opt-in OSC 52 confirmation review (`102`).
- New: Object Tree constraints, triggers, RLS policies, and `VACUUM
  (VERBOSE, ANALYZE)` SQL builders (`object-table-constraints`,
  `object-table-triggers`, `object-table-policies`, `object-vacuum-template`)
  in `src/query/object_sql.rs`, `src/app/discovery.rs`, and `src/app/update.rs`,
  drafting quoted/escaped `pg_catalog.pg_constraint`, `pg_catalog.pg_trigger`,
  `pg_catalog.pg_policies`, and non-executing `VACUUM` statements into the
  active editor as one undoable edit (`101`).
- New: Query Plan `Seq Scan`, disk-spill, and filter-discard node jumps plus
  selected node detail OSC 52 copy (`plan-jump-seq-scan`,
  `plan-jump-disk-spill`, `plan-jump-filter-discard`, `copy-plan-node`) in
  `src/query/plan.rs`, `src/app/plan.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, retaining `Hash Batches`, `Sort Method`, `Sort Space
  Type`, and `Sort Space Used` in `DISPLAY_FACTS`, cycling depth-first with
  auto-expanded ancestors, and copying sanitized bounded node details through
  opt-in OSC 52 confirmation review (`100`).
- New: Live PostgreSQL session index scan, join, and random page cost
  controls (`set-enable-indexscan`, `set-enable-hashjoin`,
  `set-enable-nestloop`, `set-random-page-cost`) extending `SessionPlannerGuc`
  with finite `0.1..=100.0` `random_page_cost` parsing, parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, and conditional `Index scan`, `Hash join`, `Nested loop`, and
  `Random page cost` rows inside **Connection details** (`099`).
- New: Object Tree navigation controls and duplicate, locks, and concurrent
  index SQL builders (`object-collapse-all`, `clear-object-filter`,
  `object-column-duplicates`, `object-table-locks`,
  `object-create-index-template`) in `src/app/tree.rs`,
  `src/query/object_sql.rs`, and `src/app/update.rs`, collapsing branches or
  clearing tree filters while preserving focused rows and drafting non-executing
  63-byte-bounded index and diagnostic SQL as one undo step (`098`).
- New: Statement-level `LIMIT 100` toggle, rollback transaction wrapper, comment
  stripper, and safe single-line minifier (`toggle-statement-limit`,
  `wrap-statement-in-transaction`, `strip-statement-comments`,
  `minify-statement`) in `src/query/statement_ops.rs` and `src/app/update.rs`,
  isolating only the active statement as a single undoable edit without
  executing SQL while preserving `'...'`, `E'...'`, `"..."`, and `$tag$...$tag$`
  literals (`097`).
- New: Results filter-to-SQL `WHERE` compiler, active sort `ORDER BY`,
  cell SQL literal paste, and column quick-stats OSC 52 summary copy
  (`insert-filter-where-clause`, `insert-result-order-by`,
  `insert-cell-sql-literal`, `copy-column-stats`) in `src/app/result_filter.rs`,
  `src/query/copy_sql.rs`, `src/app/grid.rs`, `src/ui/review.rs`, and
  `src/app/update.rs`, compiling structured filters with quoted identifiers and
  escaped `ILIKE`/`=`/`IS DISTINCT FROM`/`BETWEEN` predicates into one undoable
  editor edit without executing SQL and routing `ColumnQuickStats::render_summary`
  through value-free opt-in OSC 52 review (`096`).
- New: Object Tree health stats, index usage, column NULL coverage, and
  `ANALYZE VERBOSE` template builders (`object-table-stats`,
  `object-index-usage`, `object-column-null-check`, `object-analyze-template`)
  in `src/query/object_sql.rs` and `src/app/update.rs`, inserting quoted/escaped
  SQL into the active editor as a single undo step without executing SQL (`095`).
- New: Query Plan Explorer local navigation and bounded summary copy
  (`plan-jump-hotspot`, `plan-jump-mismatch`, `plan-expand-all`,
  `plan-collapse-all`, and `copy-plan-summary`) in `src/query/plan.rs`,
  `src/app/plan.rs`, `src/ui/review.rs`, and `src/app/update.rs`, jumping
  directly to bottleneck/mismatch nodes while expanding collapsed ancestors and
  staging a sanitized <= 1 MiB plain-text plan summary through the opt-in
  OSC 52 confirmation review without re-executing SQL (`094`).
- New: Live PostgreSQL session planner diagnostic controls (`set-session-jit`,
  `set-enable-seqscan`, and `set-parallel-workers`) using parameterized
  `pg_catalog.set_config($1, $2, false)` / `RESET` and `SHOW` read-back under
  `user_sql_gate`, surfacing `JIT`, `Seq scan`, and `Parallel workers` rows in
  **Connection details** with warning emphasis on non-default overrides (`093`).
- New: Zero-SQL Results column visibility and projection identifier actions
  (`hide-result-column`, `show-all-result-columns`,
  `insert-result-column-name`, and `insert-visible-column-list`) in
  `src/app/grid.rs`, `src/query/copy_sql.rs`, and `src/app/update.rs`, hiding or
  restoring columns while preserving sort/widths/freeze and pasting
  PostgreSQL-quoted column names or visible column projection lists into the
  active editor as one undo step without executing SQL (`092`).
- New: Offline statement-level SQL transforms (`wrap-statement-in-count`,
  `uppercase-statement-keywords`, `lowercase-statement-keywords`, and
  `duplicate-statement`) in `src/query/statement_ops.rs` and
  `src/app/update.rs`, wrapping `SELECT`/`VALUES`/`WITH` queries in `SELECT
  count(*) AS row_count`, re-casing only lexer-recognized SQL keywords
  (preserving dot-qualified members, `::` casts, strings, quoted identifiers,
  and comments), and duplicating the active statement cleanly as a single undo
  step without executing SQL (`091`).
- New: Object Tree column analytics and relation-size quick SQL builders
  (`object-select-latest`, `object-column-distribution`,
  `object-column-distinct`, and `object-table-size`) in
  `src/query/object_sql.rs`, `src/app/tree.rs`, and `src/app/update.rs`,
  inserting quoted read-only exploration queries and `regclass`-escaped size
  inspection SQL into the active editor as a single undo step without
  executing SQL (`090`).
- New: Composable structured Results filter operators (`col:^prefix`,
  `col:$suffix`, `col:empty`, `col:!empty`, `col:min..max`) and zero-SQL
  actions (`exclude-by-cell`, `filter-column-null`, `filter-column-not-null`,
  and `clear-result-filter`) in `src/app/result_filter.rs` and
  `src/app/update.rs`, stacking terms idempotently within `MAX_FILTER_TERMS =
  16` and `1024` bytes and preserving the selected source row on filter clear
  (`089`).
- New: Live session `ROLE` and `work_mem` controls (`set-session-role` and
  `set-work-mem`) via `NamePrompt`, executing `SET ROLE` / `RESET ROLE` with
  `SELECT current_user::text` read-back and parameterized
  `pg_catalog.set_config('work_mem', ...)` / `RESET work_mem` (`64kB..16GB`)
  under `user_sql_gate`, and surfacing conditional `Effective role` and
  `work_mem` rows inside **Connection details** (`088`).
- New: Offline editor buffer switcher (`switch-buffer`), buffer duplication
  (`duplicate-buffer`), safe cleanup (`close-other-buffers` preserving the
  active and pinned tabs), lexer-aware statement jumps (`next-statement`,
  `prev-statement`), and single-undo `delete-line` preserving LF/CRLF separators
  and UTF-8 caret column clamping (`087`).
- New: Result-grid direct navigation and quick controls (`jump-to-column`,
  `jump-to-row`, `sort-result-column`, `toggle-freeze-column`, and
  `reset-result-view`) plus **Jump to result column** and **Jump to result row**
  entries inside Result grid controls (`Ctrl+K g`), enabling searchable
  column jumping with cell previews (`MAX_COLUMN_JUMP_ENTRIES = 512`,
  auto-unhiding hidden columns) and 1-based visible row jumping without
  rerunning SQL (`086`).
- New: Live session `TimeZone` and `application_name` controls
  (`set-session-timezone` and `set-application-name`) via `NamePrompt`,
  validating IANA/POSIX zones (`<= 128` bytes) and printable-ASCII names
  (`<= 63` bytes) or empty/`default`/`reset` resets, executing parameterized
  `pg_catalog.set_config(...)` / `RESET` under `user_sql_gate` with `SHOW`
  read-back, and surfacing `Time zone` and `App name` in **Connection details**
  (`085`).
- New: Retained-result table CSV/JSON copy, column values copy, and `VALUES`
  CTE builder (`copy-table-csv`, `copy-table-json`, `copy-column-values`, and
  `insert-values-cte`) in `src/query/copy_sql.rs`, honoring visible columns,
  active structured filters, and local grid sort within `MAX_TABLE_COPY_ROWS = 200`
  and `1 MiB` via opt-in value-free OSC 52 confirmation or single-undo editor
  insertion (`084`).
- New: Object Tree quick `UPDATE`, `DELETE`, and qualified `"schema"."object"`
  actions (`object-update-template`, `object-delete-template`,
  `object-insert-name`, and opt-in OSC 52 `object-copy-name`) in
  `src/query/object_sql.rs`, drafting parameterized `UPDATE`/`DELETE` templates
  always guarded by primary keys or `WHERE /* add condition */ false;` without
  executing SQL (`083`).
- New: Live transaction isolation controls (`set-session-isolation` and
  `begin-transaction-isolation`) via searchable Command Palette pickers in
  `Autocommit`, executing `SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION
  LEVEL ...` and `BEGIN ISOLATION LEVEL ...` under `user_sql_gate` with `SHOW`
  read-back without mutating the editor draft or history. Elevated transactions
  show `[iso: RR]` or `[iso: SER]` in the header, and **Connection details**
  surfaces compact `Backend` PID/version, active transaction/savepoint status,
  and session/transaction isolation (`082`).
- New: Statement-level offline editor transforms (`format-statement`,
  `toggle-statement-comment`, `wrap-statement-in-cte`, and opt-in OSC 52
  `copy-statement-sql`) backed by `src/query/statement_ops.rs`
  (`MAX_STATEMENT_OP_BYTES = 1 MiB`), modifying only the active statement as a
  single undo step while preserving surrounding queries and LF/CRLF line
  endings (`081`).
- New: Live session timeout and read-only controls (`set-statement-timeout`,
  `set-lock-timeout`, `set-idle-in-tx-timeout`, and `toggle-read-only`) via the
  Command Palette and `[keys]`. Timeouts validate cleanly up to `24h` with
  authoritative `SHOW` read-back, while `toggle-read-only` updates session
  characteristics in `Autocommit` (requiring explicit confirmation before
  switching off read-only mode on `[PROD]`, and preserving server/replica
  read-only enforcement) (`080`).
- New: Offline single-row `INSERT` SQL builder (`insert-row-sql`) plus RFC 4180
  CSV and GFM Markdown row/table copy builders (`copy-row-csv`,
  `copy-row-markdown`, and `copy-table-markdown`, capped at
  `MAX_MARKDOWN_COPY_ROWS = 200` visible rows and `1 MiB`) via value-free
  opt-in OSC 52 confirmation review (`079`).
- New: Offline SQL statement outline and quick jump (`statement-outline`) via the
  Command Palette and `[keys]`. Extracts up to `500` non-empty statements from
  active editor drafts up to `1 MiB` (`src/query/outline.rs`), surfaces
  `-- @name:` labels, line ranges, and advisory keyword impact tags,
  pre-selects the active statement, renders a Spotlight SQL preview at wide
  sizes (degrading cleanly at `40x8`), and jumps the caret without mutating the
  draft or contacting PostgreSQL (`078`).
- New: Interactive transaction controls and named savepoints (`begin-transaction`,
  `commit-transaction`, `rollback-transaction`, `create-savepoint`,
  `rollback-to-savepoint`, and `release-savepoint`) via the Command Palette and
  `[keys]`, keeping the editor draft and retained results untouched. `COMMIT` on
  `PROD` connections requires explicit review confirmation, `ROLLBACK TO
  SAVEPOINT` recovers `[TX FAILED]` sessions, and wide headers show the active
  savepoint count (`[sp: N]`) while preserving safety capsules at `40x8` (`077`).
- Find guided psql commands from the main palette with searches such as
  `list views` and `repeat query`. A rejected argument paste keeps the prompt
  open for correction, and the reviewed Remove action takes one click.
- Keep the caret position and unsaved status readable in the compact editor
  title.
- Protect crash recovery when workbenches share a data directory. The first
  workbench owns the recovery slot, and a second editor warns you to save its
  drafts. A refused discard leaves the recovery decision open.
- Preserve the missing-tail warning when a recovered draft is edited and
  checkpointed again.
- Guide watch edits when the draft already has a directive. Prepare offers a
  standalone watch, and Remove asks for an edit when one line has repeated
  watch tokens.
- Keep unsaved workbench drafts recoverable after an external Unix SIGTERM.
- Show the 64-parameter limit before staging a wide guided INSERT. The
  palette keeps the draft in place and points to the column-list action.
- Guided INSERT leaves `GENERATED ALWAYS` identity and generated columns to
  PostgreSQL. When every loaded column needs that treatment, the template
  uses `DEFAULT VALUES`.
- Preserve quoted catalogue names exactly when inserting quick SQL or a
  palette selection. A carriage return inside a name stays part of that name.
- Run Statement on a trailing `\watch` polls the SQL immediately before it.
  Run Buffer watches the full SQL prefix.
- Explain when a PROD watch needs a read query before opening a review
  or sending SQL. Ordinary Run offers the one-time production review.
- Treat CRLF as one line break during caret movement, deletion and commenting.
  Enter and Duplicate line use the surrounding line ending.
- Offer watch append for read statements without named parameters. Running
  a watch on SQL with named parameters explains the requirement before
  prompting or sending SQL.
- Preserve LF and CRLF line breaks when moving SQL lines up or down.
- Insert snippets at the caret as one undoable editor change. At the tab
  limit, keep the snippet selected and explain how to open it in a new tab.
- Edit Save names and psql arguments at the caret with arrow keys, Home,
  End, Backspace and Delete. With mouse capture on, click the value to move
  the caret.
- Keep an invalid saved-query name editable and show a correction in the
  Save prompt before requesting a write.
- Complete standalone psql command names in the current editor tab with the
  existing completion shortcut. Keep the argument and undo with one step.
- Offer Keep only when a saved-query or snippet removal review cannot show
  the full filename because of redaction.
- Review the filename before Save replaces a different or externally changed
  query. Edit the name, close the review or explicitly confirm replacement.
- Ask for a fresh list when a saved query changes between preview and Open.
- Enter a pattern, display setting or watch interval directly in Prepare.
  Stage writes the complete directive in one undoable editor change.
- Allow guided removal of a psql directive with one recoverable invalid
  argument. Review the exact directive and undo the removal from the editor.
- Bind Save to the reviewed tab and revision. A late Open that changes the
  editor asks for a fresh Save confirmation.
- Add guided editing for catalogue patterns, display toggles and watch
  intervals. Apply makes one undoable draft edit.
- Show command-specific guidance when a single invalid psql argument can
  be repaired in the editor prompt.
- Keep Run available in the command palette for local psql commands while
  disconnected. Report the staged draft when the selected command needs a
  connection.
- Fixed exact catalogue commands ranking below similar commands in Prepare.
  Typing `\watch` selects the watch command or the compatible editor append.
- Recover the idle workbench layout when a terminal resize notification is
  missed.
- Keep the filter active when Enter has no match in Prepare, Saved Queries
  or Remove Saved Query, so the user can correct the search.
- Fixed Unicode clipping in command, saved-query and snippet removal
  reviews. Removal waits until the target can be fully reviewed.
- Keep the configured Close key visible in compact Prepare psql command,
  including when the filter has no matches.
- Fixed compact Saved Queries making similar names hard to tell apart. The
  picker keeps room for two choices at 40x8 and shows both ends of long names.
- Fixed stale dismissal hints in named prompts. Compact Save, Rename and
  other name prompts show their active keys and keep the input visible.
- Show the active editor tab's Save default after loading or saving a query.
  The editor keeps its title and uses a short cue for longer names.
- Fixed compact Results hiding all data rows. When the warning and column
  names fit, the grid can defer optional details to show a row at 40x8.
- Fixed the workbench after an interrupted PostgreSQL batch. It retains
  completed statement results and states the unknown query and transaction
  outcomes at compact sizes.
- Fixed hidden keys in the compact saved-query removal review. Close stays
  visible while the exact filename wraps, and Move appears once the whole
  file name is reviewable.
- Fixed the missing Cancel shortcut while a query runs at compact terminal
  sizes. The workbench shows a complete configured key even when the footer
  is full.
- Fixed the compact command palette covering the workbench header and footer.
  When a shortcut does not fit in the footer, the palette shows the active
  Choose or Close key inside the panel.
- Improved keyboard discovery for the compact command palette. With mouse
  capture off, the idle workbench footer shows a complete working Palette
  shortcut when it fits beside status and transaction state.
- Improved keyboard guidance in guided psql editing. At 40x8, an available
  edit shows its Stage or Remove command key. The removal review shows the
  active Keep key, including when dismissal is remapped.
- Fixed guided psql previews at compact terminal sizes. The picker shows the
  exact command and destination before staging, including when a new tab is
  required and all 16 tabs are open.
- Improved mouse access to guided psql editing. Open the palette from the
  workbench header, click Close or Keep to dismiss a picker, and choose Undo
  or Redo from the palette when the active editor has matching history.
- Improved SQL completion with click selection, double-click acceptance and
  wheel navigation in the editor popup.
- Fixed workbench double-click timing while a query is running.
- Fixed unqualified column completion to follow the query session's effective
  schema order, including temporary and system relations.
- Fixed the search-path editor consuming the first query after `BEGIN`.
- Fixed the chord guide covering the resize warning. The warning now shows
  the usable 40x8 minimum.
- Fixed shared-connection catalogue reads consuming the first statement after
  `BEGIN`. A deferred reload keeps the previous completion snapshot available.
- Fixed quitting with a single `Ctrl+Q` while the chord guide is open.
- Fixed duplicate column suggestions in joined queries. Completion inserts the
  selected source qualifier and preserves merged `USING` and `NATURAL JOIN`
  columns.
- Fixed: Transaction status checks preserve the ability to set isolation in a
  separate submission immediately after `BEGIN`.
- Fixed column completion for quoted table names, schema-qualified references
  and CTEs. When a bare relation name matches several schemas, completion asks
  for the schema before offering that relation's columns.
- Fixed SQL completion when the caret is inside a word or the popup is hidden
  after resizing. Database suggestions use their selected schema. Plain mode
  asks for a list number when several suggestions share the requested name.
- Fixed: Nerd Font object glyphs now use namespace braces for schemas, a
  numbered list for sequences, layers for materialized views, and blocks for
  extensions. The shield and open-lock glyph mappings also match the font.
- Improved: Press `Ctrl+K` then `Space` to show SQL completion in terminals
  that reserve `Ctrl+Space`. The command palette also opens completion in an
  offline editor.
- New: Studio Preference Tuner for first-run setup and later changes. Preview
  glyphs, themes, density, mouse reporting, and motion, then review the `[ui]`
  settings before saving. `ignatius setup --install-font` installs the bundled
  symbols font offline. `--no-setup` bypasses the first-run tuner (Feature 075).
- New: Offline local history tooling (`ignatius history search|stats|export` with
  `MAX_HISTORY_QUERY_LIMIT = 10_000`, `jsonl`/`csv`/`sql` formats, atomic file
  output, `--force`, symlink refusal, and defense-in-depth `mentions_a_credential`
  + `redact_text` sanitization) and TUI History Spotlight preview with
  `@db:`/`@env:`/`@status:` inline filters (`Feature 074`, `#211`).
- New: Prepare psql commands from a searchable picker, append a watch to a
  compatible statement, and remove an existing directive in one undoable
  edit. Remove a reviewed saved-query file to a recoverable sibling.
- Fixed: Guided psql removal preserves the caret in the remaining SQL and
  reveals the remove action at the end of a wrapped, scrollable review.
- Fixed: Saved-query and snippet removal checks the file version shown in the
  library. If the file changes, open a fresh review before removing it.
- Fixed: Saved-query previews and loads identify the same file. Saves enforce
  the read limit and acknowledge the initiating editor tab. A PostgreSQL
  backend-ending response now reports connection loss and retains SQLSTATE.
- Fixed: Snippet capture uses an unused filename, respects the resolved
  configuration directory, and reports the storage result. Removal asks for
  confirmation and keeps a recoverable copy.
- New: Structured result-grid filtering (`MAX_FILTER_TERMS = 16`, column
  predicates, `col:null` vs text `"null"`, `!negation`, numeric ordering,
  unknown-column indicator, `filter-by-cell`) and pure quoted Object-Tree quick
  SQL actions (`object-select-preview`, `object-count-rows`,
  `object-insert-template`, `object-column-list`, `MAX_OBJECT_SQL_COLUMNS = 200`)
  inserting into the editor as a single undo step (`Feature 073`, `#209`, `#210`).
- New: Configurable `idle_in_transaction_session_timeout` (`#207`) and
  `search_path` (`MAX_SEARCH_PATH_SCHEMAS = 32`, `quote_identifier` startup and
  live `Session::set_search_path`, interactive `set-search-path` switcher) across
  CLI flags, URIs, profiles, `[connection]`, `ConnectionPicker`, and `doctor`
  (`Feature 072`, `#207`, `#208`).
- New: Live result-grid column quick-stats (`ColumnQuickStats`, 10,000 distinct
  cap, strict finite `f64` numeric summary, `toggle-column-stats` via palette
  and `Ctrl+K g`) and query-ready copy builders (`insert-where-clause`,
  `insert-in-list` capped at 200 distinct non-NULL values, and opt-in OSC 52
  reviewed `copy-row-json`) (`Feature 071`, `#203`).
- New: Purely in-memory SQL editor power tools: `--` line comment toggle
  (`Ctrl+/` / `toggle-comment`), duplicate line (`Ctrl+Shift+D` /
  `duplicate-line`), move line up/down (`Alt+Up`/`Alt+Down`), non-mutating jump
  to line (`Ctrl+L` / `jump-to-line`), and bounded UTF-8-safe literal Find &
  Replace (`MAX_FIND_MATCHES = 10_000`, `Ctrl+F`/`Ctrl+H`/`F3`/`Shift+F3`,
  atomic 1-undo Replace All) (`Feature 070`, `#201`, `#202`).
- New: Libpq-compatible multi-host/multi-port sequential failover
  (`MAX_ENDPOINTS = 16`, comma-separated hosts/ports, bracketed IPv6,
  conservative `VerifyFull` default if any candidate host is non-local,
  per-endpoint `.pgpass` lookup, sequential failover without post-success retry,
  object-tree endpoint pinning) and configurable `statement_timeout` /
  `lock_timeout` (`0`, seconds, or `ms`/`s`/`m`/`h` up to 24h across CLI flags,
  URI/kv/service, profiles, `[connection]` defaults, and session bootstrap)
  (`Feature 069`, `#199`, `#200`).
- New: Saved query collections (`collection/name` under `queries_dir`),
  SQL header metadata (`-- @tag:`, `-- @tags:`, `-- @description:`), Saved
  Queries palette search and bounded multi-line SQL previews, and offline
  `ignatius queries list [--collection <NAME>] [--tag <TAG>] [--format text|json]`
  / `ignatius queries show <NAME>` with strict segment, symlink, and 1 MiB
  bounds (`Feature 068`, `#197`, `#198`).
- New: Strictly in-memory pinned result baseline snapshots (`pin-result`) and
  scrollable `ResultDiff` A/B comparison overlay (`compare-result`) with
  `SchemaDelta`, `Keyed` vs explicit `Positional` alignment, `[+]`/`[-]`/`[~]`/`[=]`
  badges, automatic clearing on target/profile switch or quit, and offline
  `ignatius result-diff` over bounded local JSON/NDJSON exports (`Feature 067`, `#195`).
- New: Adaptive 1/2/3-column `Ctrl+K` chord menu fitting all 58 workbench chords
  on `120x30+` terminals, plus session buffer tab pinning (`Ctrl+K 9` /
  `pin-buffer`, refusing accidental closes until unpinned) and single-line
  in-session tab renaming (`Ctrl+K 0` / `rename-buffer`) (`Feature 067`, `#196`).
- New: Libpq-compatible `target_session_attrs` (`any`, `read-write`,
  `read-only`, `primary`, `standby`) across `--target-session-attrs`, URI/kv
  connection strings, `pg_service.conf`, `PGTARGETSESSIONATTRS`, and profile
  `target-session-attrs`, verified on PostgreSQL via `transaction_read_only` and
  `pg_is_in_recovery()` with zero silent downgrade or retry (`Feature 066`, `#193`).
- Security: Ordinary result-cell updates (`Ctrl+K u`) now enforce optimistic
  concurrency checks in the `WHERE` predicate (`IS NULL`, or bytewise
  `pg_catalog.format('%s', ...)` `C`-collation equality against secret-bound
  `:__ignatius_old_value`), reporting `Some(0)` affected rows as a concurrent
  modification or deletion conflict without retrying (`Feature 066`, `#194`).

- Fixed: Bulk COPY export waits for PostgreSQL completion before emitting
  stdout or replacing an output file. Failures retain SQLSTATE while omitting
  server-controlled diagnostic text.
- Fixed: Exports preserve occupied partial files and destinations that appear
  before publication. A failed query connection leaves no empty partial.
- Fixed: Crash recovery keeps both editor panes and preserves the previous
  journal if the restored workspace cannot be checkpointed.
- Fixed: The read-only object-tree connection stays identifiable in
  `pg_stat_activity` when the query connection uses a long application name.
- Fixed: The workbench can show the shared object-tree connection notice
  alongside disabled or paused history.
- Fixed: SQL completion offers the scoped alias's columns when its name
  also matches a schema and the qualifier is in an expression.
- Fixed: Direct synthetic seed inserts preserve caller transactions,
  roll back failed batches and report committed server row counts.
- Fixed: Direct synthetic seed inserts into a production-classified
  target require `--confirm-production`.
- Fixed: Sync plans and synthetic seed fixtures omit session-local
  temporary tables and keep permanent and unlogged tables in dependency
  order.
- Fixed: Sync writes to a production-classified destination require
  `--confirm-production` before either connection starts.
- Fixed: Binary sync commits all destination writes together. Truncation
  can replace related tables in one transaction.
- Improved: Completion catalogue loading uses less peak memory by mapping
  rows as PostgreSQL returns them.
- Fixed: Binary sync failure diagnostics retain the transfer phase and
  SQLSTATE while keeping copied values out of error output.
- Improved: Completion catalogue loading indexes relation names while assembling
  their columns, speeding up larger catalogues.

- Fixed: SQL buffers and queries preserve UTF-8 dollar-quoted literals and
  statement boundaries after dollar-bearing unquoted identifiers.
- Fixed: Import previews and runs report source file read errors. A failed
  read prevents COPY and clears the old preview.
- Fixed: The import wizard requires the exact database name before a
  production-classified import or dry run.
- Fixed: Replace Cell checks the query backend's effective read-only setting
  before asking for a replacement value.
- Fixed: Unix SIGTERM restores the terminal when a workbench key chord or
  modal is active.
- Fixed: Dry-run import requires a transaction and reports success after
  PostgreSQL acknowledges rollback. Wrapped imports leave transactions
  started by the user under the user's control.
- Improved: Cloud providers have a 1 MiB stdout limit and a 64 KiB stderr
  retention limit. Failure diagnostics omit incomplete output.
- Fixed: A failed retained-result refresh keeps its error position with
  the retained query and preserves the active editor caret and focus.
- Fixed: Reviewed cell edits use the query session to resolve unqualified and
  `pg_temp`-qualified temporary tables.
- Fixed: A profile switch stops the previous connection's `\watch` loop.
  Bare `\watch` uses SQL from the current connection.
- Fixed: Watch errors keep positions with the watched query. Scheduled runs
  wait for an open parameter prompt or run confirmation to close.
- Fixed: Changing editor tabs clears the previous tab's error marker and
  source excerpt while keeping the server diagnostic visible.
- Fixed: Crash recovery retains a file-backed draft after its text was
  cleared, including its path and modified marker. Accepting a pending
  crash journal also preserves file-backed drafts cleared after startup.
- Fixed: The Windows x64 built-in Entra provider can launch the standard
  Azure CLI MSI when the native `az` executable is missing and the installed
  `wbin` directory is on PATH.
- Fixed: Required safety and privacy disclosures use full body-text contrast
  in clipboard, production, EXPLAIN ANALYZE and parameter reviews.
- Fixed: Connection details identify configured authentication providers by
  their actual definition, including overrides of `entra`, `aws` and `gcp`.
- Fixed: Crash recovery restores the active editor draft when empty scratch
  tabs appeared before it in the journal.
- Fixed: The generated UPDATE review shows the primary-key identity,
  value-handling explanation and prior-SELECT notice at full body-text contrast.
- Improved: Reframed Ignatius's product identity (`TAGLINE` and
  `IDENTITY_LINE`: `"the PostgreSQL workbench for your terminal"`) across
  `src/branding.rs`, CLI `--help`, `docs/product/vision.md`, and
  `docs/product/personas-and-jobs.md`, and upgraded the startup boot reveal with
  a gleaming 2-cell `Token::Focus` crest and progressive tagline reveal
  (`Feature 065`, `#144`).
- New: Added bounded `FocusPulse` (`240 ms`), `TabGlide` (`260 ms`), and
  `PlanSweep` (`420 ms`) `OutCubic` transitions, a luminous truecolour
  `ThemeCurtain` leading seam, an Objects tree overflow scrollbar and
  highlighted filter matches, a 5-cell phosphor heartbeat comet, Results
  row-gutter settle shimmer and right-aligned `row/total · col_name` coordinate
  readouts, and Editor buffer line counts (`Feature 065`, `#145`).
- New: Added live mini-workbench theme previews (`Theme: ...`) inside the `Ctrl+P`
  Spotlight palette (`PaletteCommand::SelectTheme`), 1-cell architectural drop
  shadows (`paint_overlay_shadow`) on floating modals, and a top summary KPI
  strip (`Nodes`, `Planning`, `Execution`, `Hotspot`) in the Plan Explorer
  (`Feature 065`, `#146`).
- Improved: Refreshed all 14 2x showcase stills (`docs/assets/screenshots/*.png`)
  and 6 looping animated APNGs + `-still.png` posters under `docs/assets/motion/`
  (adding `format-and-plan` and `palette-themes`), updated `banner-dark.svg` and
  `banner-light.svg`, and rewrote `README.md` (`Feature 065`, Wave 70).

- Security: Added `cargo xtask security` (`xtask/src/security.rs`) to run policy
  and supply-chain contract suites, byte-identity checks for `AGENTS.md` and
  `CLAUDE.md`, sidecar `tests.rs` hygiene checks, em/en dash checks, pinned
  `actionlint`, `zizmor`, and ANSI-stripped `gitleaks` validation using digests
  parsed directly from `.github/workflows/ci.yml`, and `cargo-deny` advisory/
  licence checks (`Feature 064`, `#138`, `#140`).
- New: In-flight query benchmarks can now be cancelled safely with `Ctrl+C`
  (`BenchmarkCancelHandle`), draining server cancel EOF within a bounded timeout,
  never holding `user_sql_gate` across `.await`, skipping Query B, and rolling
  back cleanly so the session stays in `Autocommit` with zero committed writes;
  `ignatius bench` now enforces `--allow-write` against production targets
  before opening a connection (`Feature 064`, `#139`).
- New: Added bounded `FormatRipple` (`360 ms`), `NoticeSettle` (`480 ms`), and
  `BenchSettle` (`480 ms`) transitions, SQL-aware matching bracket highlighting
  (`(...)` / `[...]` outside strings, comments, and quoted identifiers), an
  editor multi-tab pill bar and `Token::Border` split dividers, hairline `┃`/`│`
  scrollbars, inline column sort chevrons (`▾`/`▴`), and `>= 4.5:1` contrast
  enforcement across all four surface tiers for every non-border token in all
  seven built-in themes (`Feature 064`, `#141`).
- Improved: Query plan attention now scores exclusive self-time/self-cost
  (`PlanNode::exclusive_time_ms` / `exclusive_cost`) instead of root-biased
  inclusive totals, displaying proportional 5-cell micro-bars (`━━━──`) while
  reserving unclipped badge space; command palette highlights query matches,
  paints `SurfaceAlt` SQL preview cards, and draws a `┃` scroll thumb; modal
  tables gain `SurfaceAlt` headers (`modal_table_header_row`), colored benchmark
  deltas, `recessed_pill(Focus)` chord keycaps, structured cell inspector
  indent guides, and key-emphasized review rails (`Feature 064`, `#142`).
- Improved: Refreshed all 14 2x showcase stills and 4 animated motion captures
  (adding `boot-reveal.png` and `boot-reveal-still.png` from real `render_banner`
  frames), elevated `banner-dark.svg` and `banner-light.svg` with a studio
  specification matrix, and rewrote `README.md` (`Feature 064`, Wave 69).

- Fixed: Benchmarks and analysed plan comparisons no longer share the session
  with other work. Benchmark Query A and Query B ran at the same time on one
  session, and workbench statements, `\watch` or a plan diff's `EXPLAIN
  ANALYZE` could land between a `BEGIN` and its `ROLLBACK`, so a "rolled back"
  write could commit and a user's transaction could be ended. Both now hold
  the session for each run and ask the server first, refusing to start inside
  a transaction; benchmark B starts after A reports and is skipped if A fails;
  and the benchmark overlay stays open while a run is in flight, since a run
  cannot be cancelled yet.
- Security: `EXPLAIN ANALYZE` is judged by the statement it executes, so
  `EXPLAIN ANALYZE DELETE ...` now needs the production confirmation and typed
  database name in the client and `--allow-write` in `ignatius query`. Options
  are read the way the server reads them (comments are whitespace, quoted or
  unknown options fail safe), and plain `EXPLAIN` stays a read.
- Security: In the benchmark overlay, `m` only switches rollback mode and never
  runs anything by itself. With rollback off, a statement that is not a read is
  refused on a production connection and in a read-only session.
- New: Switching theme sweeps the new palette across the pane body from left
  to right in about a third of a second, behind a hard edge so every cell stays
  readable in one theme or the other. The header and footer change in the
  first frame, so `[PROD]`, `[READ ONLY]` and transaction markers are never
  split between two themes. Reduced motion, ASCII, colour off and 16-colour
  terminals switch at once (Feature 063).
- New: The Results status word of a complete, successful result settles from
  the success colour to its resting colour over about half a second, so an
  identical rerun is visibly new. Failed, cancelled and truncated outcomes keep
  their colours; 16-colour and colour-off terminals stay still, and
  256-colour terminals change once at the midpoint.
- Improved: The running indicator is a heartbeat comet that travels back and
  forth and never fills, so it can no longer read as progress, and turns amber
  while cancellation is requested.
- Improved: The workbench recedes into quiet ink behind blocking overlays while
  the header and footer stay untouched; modal badges follow a three-tier
  weight, with full capsules kept for safety states; modals fit their content;
  plan rows use tree chevrons and compact metrics; the palette prompt follows
  the glyph tier, with a placeholder and plural-aware counts.
- Improved: The footer offers an open overlay's own keys and keeps the way out
  longest; header safety capsules survive every width and density; the Results
  toolbar states a local sort once with its `retained rows only` qualifier and
  drops whole facts when narrow; the boot reveal's identity line is now "a
  quiet instrument for PostgreSQL".
- Fixed: Header clicks resolve to the column header row in compact density and
  under warnings; the snippet library blocks clicks to the panes behind it.
- Security: CI audits every GitHub Actions workflow, local action and the
  Dependabot policy with offline, digest-pinned zizmor 1.32.0, with reviewed
  exceptions pinned by contract test. Workflow scripts receive expression
  values only through the environment, contract tests enforce checkout
  credential removal and container image digests, and Dependabot version
  updates wait seven days after an upstream release.
- Improved: The README opens with how Ignatius feels to use, shows the new
  motion as animated captures rendered from real widget buffers, and carries the
  calmer identity line "A quiet instrument for PostgreSQL."

- New: Built-in `atelier` (warm obsidian-espresso editorial dark) and `paper`
  (warm archival rag-paper editorial light) palettes via `ui.theme` and
  `[theme] extends`, WCAG-verified (`>= 4.5:1` across all 4 surface elevations)
  and integrated into `SwitchTheme` cycling and `ignatius doctor`.
- Improved: Editorial TUI craft across the workbench and modal dialogs via
  `Theme::keycap` elevated rail keycaps, `Theme::recessed_pill` non-dimmed
  recessed modal badges, right-aligned wide footer hint rails, split multi-span
  pane titles with ellipsis-safe tree truncation, full-width `SurfaceAlt`
  Spotlight command palette input bars, hairline modal tab/body dividers,
  width-aware modal capsule bars (`render_capsule_bar`), and 14 2x HiDPI showcase
  captures (`workbench-atelier.png`, `workbench-paper.png`, and framed
  `error-diagnostics.png`).

- Improved: The release rehearsal verifies and retains a CycloneDX inventory
  for each packaged target's observed Rust build inputs.
- Fixed: Release trust preflight accepts SLSA v1 provenance in DSSE and
  Sigstore bundles and checks the archive name and SHA-256 together.
- New: Cell Detail opens a bounded structured tree for JSONB, arrays, ranges,
  and supported PostGIS and pgvector types. Reviewed edits recheck the original
  value, column and primary key before sending a write.
- Fixed: Cell Detail uses the column identity returned with the original
  PostgreSQL result when validating reviewed structured edits.
- Fixed: The workbench shows `Query cancelled by server` alongside the
  PostgreSQL diagnostic. Cancellation delivery errors stay scoped to their
  original query.
- Fixed: Results label earlier cancelled rows during a new query and show
  `ROLLBACK` before failed-transaction details in short panes.
- Fixed: Cell Detail accepts PostgreSQL array literals with spaces around
  elements and dimension markers. Quoted and escaped spaces remain part of
  the value.
- New: `ignatius plan-history` records local query plan and latency changes
  across schema revisions with a private, bounded catalog.
- New: `ignatius fleet` compares schema, installed extensions and selected
  settings across named profiles and reports connection and recovery health.

- New: Built-in `material` palette (`[ui] theme = "material"` and
  `[theme] extends = "material"`) inspired by Google Material Design 3 Tonal Dark
  surfaces (`#111318`, `#191C22`, `#22262E`, `#2B303A`) with Material blue,
  cyan, sage, warm amber, and coral accents, WCAG-verified across all 4 surface
  depths and added to the `SwitchTheme` cycle.

- Improved: Material 3 quiet-precision polish across TUI chrome and CLI health
  diagnostics, including `Theme::pill(Token::Focus)` key hints with subtle
  delimiters in the footer, left-vs-right group separator in the header,
  structured bold headlines and starter key pills in empty Objects and Results
  states, and aligned `STATUS  CHECK  DETAIL` output with active theme reporting
  in `ignatius doctor`.

- New: Feature `056-query-benchmarks-and-regression-suite` advances Milestone 14
  with `ignatius bench` and the `Ctrl+K '` (`query-bench`) overlay, executing
  warmup-separated multi-iteration benchmarks inside rollback-safe `BEGIN`/`ROLLBACK`
  transactions by default (`--no-rollback` opt-out), computing `p50`/`p95`/`p99`/QPS
  and 12-bucket latency sparklines, and evaluating A/B `--fail-on-regression-pct`
  gates.

- New: Feature `057-schema-snapshots-and-drift-guard` advances Milestone 14 with
  `ignatius snapshot capture|check` and `Ctrl+K "` (`schema-snapshot`), producing
  canonical, zero-row-read `pg_catalog` snapshots with deterministic SHA-256
  fingerprints (`fingerprint_sha256`) across PostgreSQL 14-18 and gating schema
  drift by `Breaking`, `Warning`, and `Info` thresholds.

- New: Feature `058-interactive-sql-notebook-runner` advances Milestone 14 with
  `ignatius runbook` and the local `Ctrl+K ?` (`sql-runbook`) overlay, parsing
  Markdown fenced SQL cells (`-- @name:`, `-- @readonly`, `-- @expect-rows:`) and
  editor `-- @cell` blocks with `classify_all` write guards, offline `--dry-run`
  planning, and plain-ASCII table/plain/JSON/Markdown reports.

- New: Feature `053-live-data-browser-and-batch-crud` advances Milestone 13 with
  `ignatius browse` and the `Ctrl+K _` (`data-browser`) keyset-paginated table
  browser + reviewed primary-key-guarded `INSERT`/`UPDATE`/`DELETE` SQL builder.

- New: Feature `054-explain-buffers-wal-and-plan-diff` advances Milestone 13 with
  `ignatius plan-diff` and `Ctrl+K /` (`plan-diff`), capturing `EXPLAIN
  (ANALYZE, BUFFERS, WAL, SETTINGS, FORMAT JSON)` safely inside rollback
  transactions and computing A/B regressions/improvements and settings diffs.

- New: Feature `055-result-analytics-and-rich-exports` advances Milestone 13 with
  zero-query column profiling (`Ctrl+K $` / `result-analytics`), standalone
  Field Industrial HTML reports, and a zero-dependency streaming Apache Parquet
  exporter across `ignatius analytics --format html|parquet` and `Ctrl+K e`.

- New: Feature `050-psql-metacommands-and-watch-mode` advances Milestone 12 with
  `psql`-style backslash meta-commands (`\d`, `\d+`, `\dt`, `\dt+`, `\dv`, `\dm`,
  `\di`, `\ds`, `\dn`, `\du`, `\dg`, `\df`, `\dx`, `\l`, `\l+`, `\conninfo`, `\x`,
  `\timing`, `\?`/`\h`) across the SQL editor and `ignatius query -c`, plus a
  bounded `\watch [N]` polling loop (`Ctrl+K :` / `stop-watch` to cancel) and
  explicit `\!` shell refusal.

- New: Feature `051-logical-replication-and-slot-manager` advances Milestone 12
  with `ignatius replication` and the `Ctrl+K #` (`logical-replication`) TUI
  overlay inspecting publications, subscriptions (redacted connection strings),
  and replication slot WAL retention risk (`ok`, `warning`, `critical`) with
  reviewed DDL insertion.

- New: Feature `052-server-config-hba-and-infra-catalog` advances Milestone 12
  with `ignatius cluster` and the `Ctrl+K @` (`cluster-config`) TUI overlay
  inspecting `pg_settings`, `pg_hba_file_rules`, extensions, tablespaces, and
  foreign data wrappers / foreign servers with secret option masking and
  reviewed DDL generation.

- New: Built-in `field-industrial` palette (`[ui] theme = "field-industrial"` and
  `[theme] extends = "field-industrial"`) delivering the Dieter Rams / Teenage
  Engineering matte slate, warm bone, signal orange, phosphor amber, and alpine
  sage palette directly out of the box and in the `SwitchTheme` cycle.

- Improved: Polished M9 and M10 TUI surfaces to uniform Field Industrial craft,
  including discrete semantic `[FINDINGS]` / `[ERRORS]` / `[WARNINGS]` capsules
  and full-width selection bars in `Ctrl+K !`, ASCII-safe dividers/gutters in
  `Ctrl+K ;`, filled warning capsules on crash recovery, 16-tab overflow windowing,
  and non-empty secondary split badges. Reconciled `README.md`, keymap/theme/parity
  docs, and planned Milestones 12-13 (`050-055`).

- New: Feature `047-restore-drills` advances Milestone 11 with
  `ignatius restore-drill`. It reads an archive table of contents with
  `pg_restore --list`, restores into a newly created scratch database from
  `TEMPLATE template0`, compares user relation counts with the source, and
  reports the outcome, duration and restored size. A passing drill drops the
  scratch database unless `--keep`; a failed drill keeps it for inspection
  unless `--drop-on-failure`. The command never restores into the source,
  requires `--allow-production` on a production target, and `--dry-run` shows
  every step with credentials redacted.

- New: Feature `048-partition-lifecycle` advances Milestone 11 with
  `ignatius partition status` and `ignatius partition plan`. Status reports
  range, list and hash parents with keys, child bounds, sizes and row estimates,
  bounded to 500 parents and 5000 partitions. Plan generates reviewed
  `CREATE TABLE ... PARTITION OF` SQL for aligned daily, weekly, monthly or
  yearly intervals, refuses overlaps and unsupported shapes, and can append
  detach and drop statements for partitions fully before `--expire-before`.
  It never executes DDL; the reviewed file belongs in the migration process.

- New: Feature `049-retention-and-growth-audit` advances Milestone 11 with a
  read-only `ignatius growth` audit. It ranks relations by total, heap, index and
  TOAST bytes, reports dead tuples and vacuum debt, measures net growth since the
  statistics reset, and lists sequence headroom and unpartitioned partitioning
  candidates. Reads are bounded to 200 relations and 200 sequences; findings are
  `sequence-exhaustion` (critical), `vacuum-debt` and `partitioning-candidate`
  (warning), with `--fail-on warning|critical` for automation. No table rows are
  read and no statistics are changed.

- New: Feature `046-schema-documentation-generator` advances Milestone 10 with a
  deterministic data dictionary generated from catalog metadata. The pure `src/dbdoc/`
  model renders Markdown with a table of contents, stable JSON, or a Mermaid `erDiagram`;
  it documents tables, views, materialized views, columns, types, nullability, defaults,
  primary and foreign keys, indexes, constraints, comments, row estimates and RLS
  policies. Reads are bounded to 500 relations and 5000 columns with truncation stated.
  `ignatius docs <target> --schema public --format markdown|json|mermaid [--output PATH] [--force]`
  is read-only and never includes table rows, credentials or connection strings.

- New: Feature `045-migration-runner-and-ledger` advances Milestone 10 with a
  forward-only migration runner. `ignatius migrate status|plan|apply|verify` discovers
  `<version>_<name>.sql` files, checksums exact bytes with SHA-256, and records applied
  versions in `ignatius_schema_migrations`. Drift and missing applied files refuse the
  whole run; each migration and its ledger row commit in one transaction; a failure
  rolls that migration back and stops. Concurrent runners serialize on an advisory lock.
  Production targets require `--allow-production`; migration files may not contain
  transaction control because the runner owns the transaction.

- New: Feature `044-sql-linter-and-safety-analyzer` advances Milestone 10 with an
  offline SQL linter. Thirteen deterministic rules cover missing `WHERE` clauses,
  `TRUNCATE`, `DROP`, `GRANT ALL`, blocking index builds, `VACUUM FULL`, `SELECT *`,
  leading-wildcard `LIKE`, non-sargable predicates, implicit cross joins and DDL
  outside a transaction. Protected literals, identifiers, dollar bodies and comments
  are masked before matching. `ignatius lint` supports table, JSON and SARIF reports,
  `--min-severity`, `--fail-on` and exit code 1; `Ctrl+K !` opens an interactive
  findings overlay that jumps the caret to a finding. It never connects or executes SQL.

- New: Feature `043-session-state-and-crash-recovery` completes Milestone 9
  (Multi-Buffer Editor & Scratchpad Persistence) with an atomic session journal
  under `<data_dir>/recovery/session_journal.json`. Unsaved buffers are
  checkpointed every two seconds and immediately on structural changes, with a
  1 MiB per-buffer and 24 MiB journal bound; writes go to an fsynced temporary
  sibling and are published by rename. On startup an unrecovered journal raises
  a phosphor amber `[CRASH RECOVERY: n UNSAVED BUFFERS]` capsule in the editor,
  where `Ctrl+K r` restores every tab with its title, file path, cursor, dirty
  marker, and split layout and `Ctrl+K d` discards it. A normal quit flags the
  journal clean, and quitting before deciding preserves the crashed journal
  rather than overwriting it. New headless routes `ignatius recovery status`,
  `ignatius recovery restore --format sql|json` (non-destructive) and
  `ignatius recovery discard` cover scripted recovery. Sessions started with
  history disabled or `--no-history` never persist recovery state.

- New: Feature `042-persistent-scratchpad-and-snippet-library` advances Milestone 9
  (Multi-Buffer Editor & Scratchpad Persistence) with the pure `src/snippet/` snippet
  and scratchpad library engine; 8 curated production built-in PostgreSQL templates
  (`cache-hit-ratio`, `table-sizes`, `active-locks`, `index-bloat`, `kill-idle-tx`,
  `keyset-pagination`, `upsert-conflict`, and `audit-trigger`); category organization
  (`SnippetCategory`: `All`, `Admin`, `Performance`, `Patterns`, `User`); search and
  filter capabilities; file persistence for user-defined scratchpads in `~/.config/ignatius/snippets/`
  with path-traversal safety boundaries; scriptable headless CLI subcommand `ignatius snippet`
  (`list`, `show <NAME>`, `add <NAME> [--sql <SQL> | --file <PATH>]`, formats: `--format table|json|sql`);
  and the interactive `Ctrl+K ;` (`snippet-library`) Dieter Rams Field Industrial snippet browser
  overlay featuring top hardware capsules (`[SNIPPETS: n/total]`, `[CATEGORY: ...]`, `[SCOPE: BUILT-IN | USER]`),
  dual split layout (left 40% snippet selector list, right 60% syntax-highlighted SQL preview with
  title, description, and usage instructions), hotkey navigation, category cycling (`Tab`),
  direct buffer insertion (`Enter`), instant new buffer tab spawning (`n`), buffer capture (`a`),
  and user snippet deletion (`d`).

- New: Feature `041-multi-tab-and-split-editor-buffers` begins Milestone 9 (Multi-Buffer
  Editor & Scratchpad Persistence) with the pure `src/buffer/` multi-buffer engine;
  support for up to 16 concurrent SQL editor buffers (`EditorBuffer`, `BufferManager`,
  `EditorSplitMode`: `None`, `Vertical`, and `Horizontal`) with isolated undo/redo stacks,
  independent cursor tracking, and file path bindings; Dieter Rams Field Industrial tactile
  tab bar in `src/ui/widgets/editor.rs` with hardware status capsules (`[BUFFERS: n/16]`,
  `[SPLIT: VERTICAL]`), phosphor amber active tab styling (`[1: query.sql *]`), and dual
  split-pane rendering (side-by-side vertical and stacked horizontal); dedicated chords
  and key bindings in `src/ui/keymap.rs` (`Ctrl+K =` new buffer, `Ctrl+K -` close buffer,
  `Ctrl+K }` / `Ctrl+K {` cycle buffers, `Ctrl+K \` toggle split mode); and CLI multi-file
  preloading via `ignatius --file <PATH>...`.

- New: Feature `040-synthetic-test-fixture-generator` completes Milestone 8 (Cross-Environment
  Data Synchronization, Masking & Seeding) with the pure `src/seed/` synthetic test fixture
  generator; deterministic reproducible 64-bit pseudo-random number generator (`DeterministicPrng`);
  inferred column generation strategies (`SeedStrategy`: integers, fixed-point decimals, UUIDs,
  human names, emails, company names, phone numbers, addresses, booleans, dates, timestamps,
  enums, and foreign key parent sampling); referential integrity table orchestrator (`TableGenerator`,
  `generate_fixtures`); live catalog analyzer in `Session::analyze_seed_plan` and transactional batch
  executor in `Session::execute_synthetic_seed`; scriptable `ignatius seed` CLI subcommand (`--schema`,
  `--table`, `--rows`, `--seed`, `--insert`, `--format sql|jsonl|csv|table`, `--output`, `--force`);
  and the interactive `Ctrl+K +` (`synthetic-seed`) TUI Synthetic Seeding Cockpit featuring
  Dieter Rams hardware capsules (`[TABLES]`, `[ROWS/TABLE]`, `[PRNG SEED]`, `[TOTAL ROWS]`, `[INTEGRITY]`),
  split-pane table and column strategy inspector, generated mock preview, and seed cycling.

- New: Feature `039-cross-database-copy-and-sync-pipelines` delivers the pure
  `src/sync/` cross-database copy and synchronization engine with Kahn's topological
  sorting over foreign key constraint dependency DAGs (`DependencyGraph`, `SyncPlan`,
  `SyncReport`, `SyncTableProgress`); live PostgreSQL catalog extractor and streaming
  binary COPY executor in `Session::discover_table_dependencies` and
  `Session::execute_sync_pipeline` (streaming 64 KiB chunks directly between source
  and target socket connections with bounded memory overhead); the scriptable
  `ignatius sync` CLI subcommand (`--source`, `--target`, `--schema`, `--table`,
  `--truncate`, `--cascade`, `--dry-run`, `--format table|json|plain`, `--output`, `--force`);
  and the interactive `Ctrl+K |` (`data-sync`) TUI Cross-Database Sync Pipelines cockpit
  featuring Dieter Rams hardware capsules (`[TABLES]`, `[TOPOLOGY]`, `[MODE]`, `[TRUNCATE]`,
  `[PROTOCOL]`), tabbed views (`[1] Dependency Graph & Sync Plan`, `[2] Live Transfer Telemetry`),
  in-place safety toggles (`[d]` dry-run, `[t]` truncate), and refresh (`[r]`).

- New: Feature `038-data-masking-and-anonymization-rules` delivers the pure
  `src/mask/` data masking and PII anonymization engine; live PostgreSQL
  catalog analyzer in `Session::analyze_data_masking` (scanning table schemas,
  inferring sensitive categories, and calculating confidence scores); the scriptable
  `ignatius mask-rules` CLI subcommand (`--schema`, `--view-prefix`, `--format table|json|plain|sql`,
  `--output`, `--force`); and the interactive `Ctrl+K )` (`data-masking`) TUI Data Masking
  & Anonymization Rules overlay featuring Teenage Engineering status capsules (`[CANDIDATES]`,
  `[POLICIES]`, `[VIEW PREFIX]`, `[ENGINE]`), tabbed navigation (`[1] Sensitive Columns & Rules`,
  `[2] Generated Masked Views SQL`), interactive rule cycling (`[Space]`/`[Enter]`), and
  hotkeys `[c]` (copy SQL via OSC 52) and `[r]` (refresh).

- New: Feature `037-connection-pool-and-pgbouncer-telemetry` delivers the pure
  `src/pool/` connection pool, PgBouncer metrics, and server saturation telemetry
  engine; live PostgreSQL and PgBouncer probe in `Session::connection_pool_telemetry`
  (detecting PgBouncer administrative consoles via `SHOW POOLS` / `SHOW STATS`,
  and falling back to grouping `pg_stat_activity` and blocked query events for
  direct PostgreSQL connections); the scriptable `ignatius pool-stats` CLI subcommand
  (`--section all|pools|server|wait`, `--format table|json|plain`, `--output`, `--force`);
  and the interactive `Ctrl+K *` (`connection-pool`) TUI Connection Pool & PgBouncer
  Telemetry overlay featuring Teenage Engineering status capsules (`[MODE]`,
  `[SATURATION]`, `[HEADROOM]`, `[ACTIVE]`, `[IDLE]`, `[WAIT QUEUE]`, `[POOLS]`),
  tabbed diagnostics (`[1] Pool Allocations & Queues`, `[2] Server Connections & Saturation`
  with visual saturation progress bar and state breakdown, and `[3] Client Wait Forensics`
  with dual-pane table and query detail inspector), and hotkeys `[c]` (copy waiting query
  via OSC 52) and `[r]` (refresh).

- New: Feature `036-transaction-and-wal-observability` delivers the pure
  `src/telemetry/` transaction throughput, WAL, checkpointer, and replication
  telemetry engine; live PostgreSQL `Session::wal_and_transaction_telemetry`
  (checkpointer metrics across PG 14-18, WAL write rates, buffer full events,
  archiver stats, database commit/rollback ratios, XID wraparound horizons, and
  streaming replication standby lag) primitives; the scriptable `ignatius wal-stats`
  CLI subcommand (`--section all|checkpointer|wal|transactions|freeze|replication`,
  `--format table|json|plain`, `--output`, `--force`); and the interactive
  `Ctrl+K &` (`wal-observability`) TUI Transaction & WAL Observability overlay
  featuring Teenage Engineering status capsules (`[COMMITS]`, `[ROLLBACK]`,
  `[WAL WRITE]`, `[CHECKPOINTS]`, `[MAX XID AGE]`, `[STANDBYS]`), tabbed
  diagnostics (`[1] Checkpoints & WAL`, `[2] Transactions & XID Freeze`,
  `[3] Replication & Standbys`), visual XID wraparound horizon bars, and standby
  node detail inspector.

- New: Feature `035-index-advisor-and-bloat-forensics` delivers the pure
  `src/advisor/` index advisor and bloat forensics engine;
  live PostgreSQL `Session::analyze_indexes` (redundant, duplicate, prefix-covered,
  unused, bloat estimation, unindexed foreign keys) and `Session::test_hypothetical_index`
  (HypoPG harness) primitives, the second of which no command or key uses yet; the scriptable
  `ignatius index-advisor` CLI subcommand (`--section all|redundant|bloat|unindexed|hypo`,
  `--format table|json|plain`, `--output`, `--force`, `--min-size`); and the
  interactive `Ctrl+K ^` (`index-advisor`) TUI Index Advisor and Bloat Forensics
  overlay featuring Teenage Engineering status capsules (`[HEALTH]`, `[RECLAIMABLE]`,
  `[REDUNDANT]`, `[BLOATED]`, `[UNINDEXED FK]`, `[HYPOPG]`), `[1] Redundant & Unused`,
  `[2] B-Tree Bloat`, and `[3] Unindexed Foreign Keys` tabs, dual-pane list and detail
  inspectors, and hotkeys `[e]` (load non-blocking cleanup/creation SQL into the editor)
  and `[c]` (copy SQL to clipboard via OSC 52).

- New: Feature `034-query-performance-and-stat-statements` delivers the pure
  `src/perf/` query execution performance profiling engine; live PostgreSQL
  `Session::query_performance` (from `pg_stat_statements` with buffer cache hit ratios,
  mean/min/max/stddev execution latencies, and I/O reads/writes) and `Session::reset_performance_stats`
  primitives; the scriptable `ignatius profile-queries` CLI subcommand (`--sort`,
  `--limit`, `--min-calls`, `--format table|json|plain`, `--output`, `--force`, `--reset`);
  and the interactive `Ctrl+K %` (`query-performance`) TUI Query Performance Forensics
  overlay featuring Dieter Rams status capsules, dual-pane ranked queries and statement
  inspectors, hotkey metric sorting (`[m]`, `[t]`, `[c]`, `[r]`, `[h]`), `[e]` editor loading,
  and guarded stats reset prompts (`[!]` / `[Enter]`).

- New: Feature `033-listen-notify-and-maintenance-ops` delivers the pure
  `src/ops/` maintenance planning, lock level estimation, pub/sub notification,
  and progress telemetry engine; live PostgreSQL `Session::notifications`,
  `Session::listen_channel`, `Session::unlisten_channel`, `Session::notify_channel`,
  `Session::execute_maintenance`, and `Session::query_maintenance_progress` primitives
  with background asynchronous `AsyncMessage::Notification` stream capture;
  the scriptable `ignatius listen`, `ignatius notify`, and `ignatius maintain`
  CLI subcommands; and the interactive `Ctrl+K >` (`maintenance-ops`) TUI Maintenance
  Operations & Pub/Sub Monitor overlay featuring `[1] Pub/Sub Monitor`,
  `[2] Maintenance Runner`, and `[3] Live Progress Telemetry` tabs, `[v]` operation
  cycling (`VACUUM`, `ANALYZE`, `REINDEX`, `CLUSTER`), `[p]` production safety
  confirmation toggle, `[l]` listen, `[n]` notify, `[r]` execution, and `[e]` reviewed
  maintenance SQL drafting into the editor with undo support and zero hidden writes.

- New: Feature `032-plpgsql-routine-runner-and-profiler` delivers the pure
  `src/routine/` routine signature parsing, call generation, and profiling engine;
  live PostgreSQL `Session::discover_routines`, `Session::execute_routine`, and
  `Session::profile_routine` execution primitives with safe transactional savepoint
  rollback (`BEGIN; SAVEPOINT ...; ROLLBACK;`) and asynchronous `RAISE NOTICE` capture;
  the `ignatius run-routine` and `ignatius profile-routine` CLI subcommands; and
  the interactive `Ctrl+K (` (`routine-runner`) TUI Routine Runner and Profiler
  overlay featuring `[1] Select Routine`, `[2] Arguments & Test Harness`, and
  `[3] Profiler & Findings` tabs, `[s]` savepoint rollback protection toggle,
  `[r]` execution, `[p]` profiling, and `[e]` reviewed routine invocation SQL
  drafting into the editor with undo support and zero hidden writes.

- New: Feature `028-data-import-export-and-backup` delivers the pure
  `src/transfer/` bulk data transfer, streaming COPY, and backup/restore engine;
  live PostgreSQL `Session::execute_import` and `Session::execute_export` streaming
  primitives; the `ignatius import`, `ignatius export`, `ignatius backup`, and
  `ignatius restore` CLI subcommands; and the interactive `Ctrl+K <` (`import-data`)
  TUI Bulk Data Import Wizard overlay featuring `[1] Source File`, `[2] Column Mapping`,
  and `[3] Review & Run` steps, `[Space]` skip toggle, `[d]` transactional dry-run toggle,
  and `[e]`/`Enter` reviewed `COPY ... FROM STDIN` SQL drafting into the editor with
  undo support and zero hidden writes.

- New: Feature `030-visual-schema-designer-and-migrations` delivers the pure
  `src/migration/` schema diff, visual table designer, and transactional migration
  engine; live `pg_catalog` schema extractors (`Session::schema_snapshot` and
  `Session::schema_diff`); the `ignatius diff` CLI subcommand (`--source-schema`,
  `--target-schema`, `--target2`, `--format sql|tree|json`, `--output`, `--force`);
  and the interactive `Ctrl+K k` (`schema-diff`) TUI Schema Diff, Table Designer,
  and Migration Generator overlay with `[1]`/`[2]`/`[3]` tabs, column focus
  navigation, `[r]` live refresh, and `[e]`/`Enter` reviewed `BEGIN; ... COMMIT;`
  transactional migration drafting into the editor with undo support.
- New: Feature `031-roles-privileges-and-rls-auditor` delivers the `ignatius audit`
  CLI subcommand with `--section roles|rls|grants`, `--schema`, `--format table|json`,
  and `--output`, plus the interactive `Ctrl+K t` (`security-audit`) TUI Security &
  RLS Auditor overlay featuring `[1]`/`[2]`/`[3]` section tabs, `[r]` live snapshot
  refresh, and `[e]`/`Enter` reviewed remediation / role / grant SQL drafting into the
  editor with undo support and zero hidden writes.
- New: Feature `029-server-activity-and-locks-dashboard` delivers the `ignatius activity`
  CLI subcommand with `--locks`, `--format table|json`, and `--output`, plus the
  interactive `Ctrl+K j` (`server-activity`) TUI Server Activity & Locks Dashboard
  featuring `[l]` Lock Blocker Tree toggle, `[r]` live refresh, and `[c]`/`[x]`
  reviewed `pg_cancel_backend` and `pg_terminate_backend` SQL drafting into the
  editor with undo support.
- New: Feature `027-deep-catalog-and-ddl-generator` delivers a pure `src/ddl/`
  synthesis engine and `Session::generate_ddl` `pg_catalog` extractor covering
  enums, sequences, tables (constraints, non-duplicate indexes, triggers), views,
  materialized views, overloaded functions/procedures, and extensions; the
  `ignatius ddl` CLI subcommand (`--schema`, `--object`, `--drop`, `--output`,
  `--force`); and TUI `Ctrl+K d` Definition / DDL overlay enhancements (`d` to
  Toggle DROP with `DROP ... IF EXISTS ... CASCADE`, `e` or `Enter` for Load in Editor
  with undo support).
- New: Feature `026-schema-er-diagrams` delivers an interactive Schema ER Diagram
  overlay (`Ctrl+K m` / `schema-diagram`) with 1-hop / 2-hop / all-tables
  neighbourhood filtering and live Unicode/Mermaid toggle, plus the `ignatius diagram`
  CLI subcommand exporting `mermaid`, `dot`, `svg`, `ascii`, and `unicode` diagrams
  from live `pg_catalog` primary-key and foreign-key metadata.
- New: 4-tier painted surface elevation hierarchy (Surface, SurfacePane, SurfaceAlt,
  SurfaceOverlay) and 4-tier colour depth (TrueColor, Indexed256, Basic16, None)
  with `--color-depth` CLI flag and `ui.color-depth` configuration overrides. Basic16
  and None fall back cleanly to unpainted surfaces.
- New: Neovim/LazyVim-style SQL editor CursorLine (full-width SurfaceAlt highlight
  when focused) and CursorLineNr (Token::Focus bold electric blue when focused,
  Token::Header when unfocused).
- New: Neo-tree semantic object icons and full-row selection bars in the Objects
  explorer, distinguishing schemas, tables, views, sequences, functions, indexes,
  extensions, and primary key columns.
- New: Telescope-style command palette and plan explorer overlays with full-width
  selection bars and syntax-highlighted SQL in the 60% right-hand preview pane
  for saved queries and execution history.
- New: Blink.cmp-style completion popup with full-width selection highlight and
  distinct semantic tokens for SQL keywords, functions, tables, columns, and CTEs.
- Improved: full-width SurfaceAlt statusbars for header and footer chrome, featuring
  a `Theme::pill` brand badge, the `\u{25c9}` (`◉`) database glyph avoiding macOS CJK
  fallback, and multi-span semantic connection target segments.
- Improved: elevated SurfaceAlt Results column header bar, multi-span semantic grid
  toolbar with Token::Border delimiters and Token::Focus column accents, and
  structured multi-span coloured prefixes for diagnostic query error labels.
- Improved: Plan Explorer tree with full-width selection bars and multi-span cost,
  timing, and row metric labels.
- New: Results grid range line displays visible slice and retained total
  (`rows M-N of Total retained`), 3-state local column sorting (natural,
  ascending, descending), and draggable column dividers with widths bounded
  between 4 and 64 character cells.
- New: first-frame connecting shell renders immediately from frame 1 with named
  progress steps (`resolving profile`, `acquiring credential`, `TLS handshake`,
  `server handshake`, `loading catalogue`), elapsed connection timing, sanitized
  target display, unconfigured welcome guidance, and a bounded boot reveal
  wordmark.
- New: first-class mouse support enabled by default (`ui.mouse = true`) with 1:1
  keyboard parity across all interactive panes, including click to focus and
  select, double-click actions, draggable split bars and column dividers, wheel
  scrolling without moving focus, and Shift-drag pass-through for terminal text
  selection.
- Improved: quiet chrome header renders compact status capsules across four core
  domains (connection, transaction/mode, catalogue/schema, and execution status)
  with 200 ms elapsed gating to suppress visual flicker on fast queries.
- Improved: command palette opens at 80% terminal height with a 60% right-hand
  contextual preview pane for definitions, saved queries, connection profiles,
  and catalogue dependencies using retained in-memory metadata without network
  calls or secret exposure.
- Improved: bracketed paste safely accepts arbitrary SQL up to 1 MiB with LF
  normalization, prevents accidental execution of multiline statements with
  trailing newlines, safely delivers secret input into masked password prompts
  without terminal echo, and visibly reports unhandled paste events on
  non-editable surfaces.
- Improved: long SQL lines retain only visible/caret display metadata, reducing
  transient memory and render work while preserving the same SQL, gutter,
  selection and completion geometry.
- Fixed: long SQL lines keep the editor caret in view, with a fixed gutter
  and matching completion/hit geometry for wide, combining and escaped-control
  text. Horizontal viewing preserves source SQL, scalar columns and undo state.
- New: manual custom themes inherit a built-in palette and validate every
  resolved colour before use, including inactive definitions. The command
  palette's Switch theme entry changes appearance for the current session,
  preserving active SQL, query progress and input owners. `ui.theme = "auto"`
  queries terminal background luminance over OSC 11 with a 100 ms timeout and
  late-reply suppression, choosing `light` or `dark` and reporting the outcome
  in `doctor`.
- Fixed: dark/light NULL and SQL comment colours meet the resolved 4.5:1 text
  threshold on overlay surfaces as well as the frame, pane and striped rows.
- Fixed: selected command-palette groups and details use the selection ink
  instead of retaining pale text on a pale fill. Semantic emphasis and
  colour-off selection remain available.
- Fixed: full-screen startup and doctor honor `[ui] color`, with explicit
  `--color` taking precedence. Plain, NO_COLOR and TERM=dumb keep colour off;
  doctor distinguishes automatic policy from an explicit override.
- Fixed: selected fields in expanded Results keep readable text on the selection
  fill, including headers and NULL markers. Semantic emphasis and colour-off
  selection are preserved.
- Improved: buffered executions share a 32 MiB logical occupied-result-data
  allowance across result sets, alongside the existing row and per-cell caps.
  Complete retained prefixes and unavailable descriptions are reported without
  changing PostgreSQL outcomes, affected rows or transaction behavior.
- Improved: Results keeps a bounded execution-level loss summary, including
  losses in later result sets, and refuses unavailable-data copy, inspection,
  cell update and retained-file export before effects. Unavailable JSON results
  explicitly carry `data_unavailable` and `source_column_count`; known-result
  schemas and complete streaming exports remain unchanged.

- Security: server notice retention after driver connection is bounded by a
  whole-operation count/retained-text allowance, with explicit omission,
  shortening and uncertain accounting. Statements and transaction outcomes are
  unchanged; driver allocation, aggregate results and process RSS remain
  separate limits.
- Improved: scripted/plain/export/plan paths retain client notice accounting on
  failure as well as success. JSON adds accounting to the existing single error
  object; the TUI keeps pending counts with an explicit snapshot reader and
  acknowledgement while preserving protected review geometry.
- Fixed: streaming exports count only complete accepted row encodings. Failed
  or partial row writes no longer advance progress. An unsuccessful partial-
  file flush reports an unconfirmed file-row count while preserving best-effort
  recovery and the existing exit 9 and complete-file finish behavior.
- Improved: help wraps complete active key labels/descriptions, scrolls locally
  and keeps its navigation/close rail visible. Reading, typing and paste no
  longer edit covered SQL. Explicit commands reveal their surface, nested
  palettes/inspectors retain ownership, and Space bindings now say `Space`.
- Fixed: buffered CSV, TSV, NDJSON, Markdown and INSERT now disclose discarded
  rows on stderr with retained/received counts, including a completed prefix
  before a later error. Data bytes and execution exit codes stay unchanged;
  table/JSON keep existing in-band counts. Streaming help now states that
  individual values, rows and driver frames still use memory.
- Security: interactive sending reviews keep complete warning and exact UPDATE
  content reachable by keyboard, retain a fixed input/command area, and refuse
  acceptance until the current final page is visible. Insufficient terminal
  space refuses sending. New frame/backend size facts govern admission; a
  resize that first arrives with confirmation requires a fresh confirmation
  after repaint. Older cell-update metadata cannot replace a newer input owner.
- Fixed: panic cleanup uses the modes actually acquired, including mouse
  capture, before previous-hook details. Notices distinguish successful cleanup
  from a failed attempt and do not assert a database write outcome.
- Improved: `[ui] density = "comfortable"` (default) or `"compact"` selects
  one consistent spacing table. Compact removes the empty grid toolbar row
  while retaining notices; footer hints are capped at six or four complete
  key/action pairs. Preferred overlay clearance preserves usable input rows.
- Fixed: Unix SIGTERM handling is registered before full-screen terminal
  acquisition, closing the startup window where termination could bypass
  restoration. Registration failure refuses startup before taking terminal
  modes; received termination uses the existing quit path.
- Improved: resize panes with `Ctrl+K ,` and `Ctrl+K .`, and zoom or restore
  the focused pane with `Ctrl+K z`. Paging follows the drawn editor, grid, tree
  or Plan area. Session-local preferences survive resizing, while errors and
  transaction recovery remain visible and modal input keeps ownership.
- Security: update rustls 0.23.46, rustls-webpki 0.103.16, Tokio 1.53.3,
  ctutils 0.4.4 and webpki-root-certs 1.0.11 to address the current TLS,
  certificate, constant-time crypto and I/O-safety advisories. Direct rustls
  and Tokio minimums exclude the affected releases; dependency policy is
  unchanged and the broader workspace audit includes development tooling.
- Security: named parameters now require a fresh confirmation that
  `standard_conforming_strings` is on. Buffered runs recheck between statements;
  a refusal keeps completed work without sending the suffix, changing settings
  or rolling back. Streaming keeps PostgreSQL's whole-message transaction
  semantics. User-SQL operations on one session serialize the check and send;
  cancellation remains independent.
- Security: configuration migration reserves private backup files exclusively,
  preserves ordinary and dangling-link collisions, and syncs the exact parsed
  source bytes before replacement. Failed writes remove only their own partial
  backup; a completed backup survives a later configuration-replacement failure.
- Security: parameterized execution and export omit server-controlled error
  text that can echo replacement/key values, including transformed values.
  SQLSTATE, failure classification and statement position remain available.
  After the first parameterized send, notices stay value-free until disconnect;
  the privacy omission is stated explicitly.
- Security: saved-query load/save refuses linked or non-regular entries, and
  listings skip them. Query saves, configuration writes and history trimming
  use exclusive, owner-only temporary files and synced atomic replacement,
  preserving unrelated stale files and link targets after interrupted work.
- Fixed: queued profile failures and initial catalogue reloads retain their
  connection generation. A superseded profile resolver also checks identity
  while holding the reconnect-target lock before installing its target.
- Fixed: pasted text now reaches the interactive client. The terminal has
  requested bracketed paste since the first release and the runtime discarded
  every paste event, so pasting into the full-screen client did nothing. A
  paste now inserts at the caret as one undoable edit, normalises CRLF and CR
  to LF, refuses text over 1 MiB with the limit named, and reaches masked
  prompts without echo. A paste that cannot be accepted says it was ignored
  instead of disappearing silently; plain mode, machine output and history are
  unchanged.
- Security: provider error output now redacts inline HTTP authorization header
  values, including quoted and repr-style forms, and bare bearer tokens before
  they can reach a diagnostic or log. A provider stderr probe showed that
  `Authorization: Bearer <token>` survived the single redaction implementation;
  the missing shape was added rather than a second redactor.
- Improved: Results now offers an explicit retained-result refresh through
  portable `F6`, an enhanced-terminal `Ctrl+Shift+R` alias, the command palette
  and its contextual footer. It reuses the
  exact source behind the completed result rather than the editable buffer,
  refuses multi-statement and non-read-classified sources, prompts again for
  named parameters, and reports the actual outcome without retry or passive
  replay. The normal execution, history, cancellation, parameter privacy and
  machine-output boundaries remain in force.
- Improved: `Ctrl+K u` and the command palette can now prepare a reviewable
  result-cell `UPDATE` for a conservative direct single-table `SELECT`. Live
  primary-key and privilege metadata is resolved in the session, production
  and read-only sessions refuse before replacement input, and the separate
  review shows the exact bound statement before one parameterized execution.
  Esc sends nothing, stale result identity is rejected, and the source result
  is never rerun automatically. Printable `u`, scripted output and history
  remain unchanged apart from the safe update template when it really runs.
- Improved: named `:parameter` placeholders now prompt once per distinct name in
  first-use order in both clients. The full-screen prompt shows progress and a
  mask, plain mode keeps prompts on stderr without echo, and scripts can map
  `--param-env NAME=VARIABLE` without putting secret values in arguments. Empty
  text is valid, repeated names share one value, literal-safe binding refuses
  NUL, and template SQL remains the only form kept in history or logs. Server
  positions from the expanded request are reported as unavailable rather than
  mapped to a misleading template caret.
- Improved: interactive result export now opens a searchable save-as palette for
  CSV, TSV, JSON, NDJSON and Markdown before asking for a path. It states the
  retained and filtered row scope, never guesses from the filename extension,
  and keeps the existing no-overwrite and partial-file boundaries. Scripts can
  request explicit `--format insert --insert-table TABLE` output with quoted
  identifiers, SQL NULL and escaped text literals; ambiguous columns, NUL text,
  missing tables and `--no-header` are refused, and generated SQL is never
  executed automatically.
- Improved: when named profiles are configured, starting the interactive client
  without a target opens a searchable connection picker with a default route
  and safe profile hints. `Ctrl+K n` opens it again after a quiet session;
  selecting a row resolves through the existing profile and credential routes,
  while passwords, tokens and unknown profile fields stay out of the interface.
  Switching clears old server facts and results but keeps the SQL buffer and
  local reading preferences. Plain and scripted commands remain unchanged.
- Improved: the SQL editor can format the complete pending buffer locally with
  `Ctrl+Shift+F`, `Ctrl+K q`, the command palette, or plain-mode `\format`.
  Clause and predicate layout is deterministic and idempotent, protected
  strings, identifiers, dollar bodies and comments remain byte-for-byte exact,
  and a changed buffer is one undoable edit with cursor recovery. Empty,
  ambiguous and over-limit input stays untouched with a next action; formatting
  never contacts PostgreSQL, writes history or files, or mixes with result
  stdout.
- Improved: `Ctrl+K c`, the cell inspector, and the command palette can now ask
  before copying one retained text cell through an opt-in OSC 52 terminal write.
  The confirmation shows row, column, and UTF-8 size without showing the value;
  NULL, stale, oversized, disabled, and failed writes send nothing. Success
  reports only bytes and characters written and flushed, with clipboard
  acceptance unconfirmed. Printable `c`, machine output, history, export, and
  SQL editing remain unchanged.
- Improved: query plans are now a readable, bounded tree in the Results pane.
  `Ctrl+K l` reads a structured estimate for the statement under the cursor;
  `Ctrl+K a` explicitly confirms before `EXPLAIN ANALYZE` executes it. The view
  distinguishes planner cost units from observed milliseconds, shows rows,
  width, startup and total time and loops when supplied, marks estimate
  mismatches and the attention basis, and restores the ordinary result without
  adding generated SQL to history or machine output.
- Improved: the first frame, empty panes and blocked states now explain a safe
  next action. The footer follows focus with no more than five contextual hints,
  uses configured keys, and keeps the command palette searchable by intent with
  prerequisite wording for unavailable actions. Opening, searching and
  dismissing discovery is presentation-only and does not change SQL, results,
  history, files, metadata or scripted output.
- Improved: the interactive result grid is now a workable local view. `Ctrl+K g`
  opens searchable controls for stable retained-row sorting, source-column
  visibility, bounded widths, optional server type labels, and a frozen first
  visible column. Reset and new-result boundaries are explicit, selection keeps
  its source-row identity, and narrow, ASCII, no-colour, partial-metadata, and
  unavailable-type states remain readable. The view never rewrites or reruns
  SQL, fetches another page, changes scripted output, or changes history.
- Improved: query errors now map PostgreSQL statement-relative positions to a
  UTF-8-safe editor caret and token marker, keep line and column visible in
  words, and label stale or unmappable buffers instead of guessing. Constraint
  failures promote server-supplied schema, relation, column, and constraint
  context, while plain mode renders the same safe source excerpt and failed JSON
  queries keep stdout empty with one structured diagnostic on stderr.
- Improved: schema-aware completion now reads one PostgreSQL catalogue snapshot
  with bounded visible lists for both the full-screen editor and plain mode. It offers
  cursor-scoped tables, views, functions and columns through aliases, accepts
  quoted identifiers in one undoable edit, keeps loading and stale states
  truthful, and remains useful in ASCII, no-colour and screen-reader workflows.
- Improved: the interactive palette now opens a read-only connection and auth
  details surface. It names the target, environment, server posture, TLS
  guarantee, and the safe cloud credential route for Entra, AWS, Google Cloud,
  and configured providers without refreshing or displaying tokens.
- Fixed: a cell update prepared from `SELECT ... FROM ONLY t` could be sent to
  a different relation named `only` when one existed in the search path, using
  row identity read from `t`'s result. A `FROM ONLY` source is now refused with
  a clear reason, because the generated update would not carry `ONLY` and could
  reach inherited rows. A quoted relation named `"only"` still works.

## [0.1.0]

Not released. These are the notes of the first development candidates, which came
before `0.1.0-rc.1`.

- Improved: the non-publishing candidate workflow now re-verifies all three
  target bundles and aggregates their records, archives and checksums into one
  run-scoped evidence bundle. Missing, duplicate, unsupported or
  identity-mismatched target records fail closed, and aggregate readiness stays
  blocked until the remaining evidence and authorization gates exist.
- Security: debug logging now accepts only the levels `off`, `error`, `warn`,
  `info`, `debug` and `trace`, admits only Ignatius-owned trace targets, and
  redacts each complete event before writing it. Earlier development candidates
  enabled PostgreSQL driver debug tracing, which persisted full SQL text despite
  the documented logging boundary. A statement now appears only as its job id
  and character count, and dependency target directives fail closed.
- Removed a dead action. `Newline` had no key, no chord and no producer: Enter
  reaches the editor's line break through `Activate`, and had done since the
  beginning. Its handling arms were unreachable code in four match statements.
- Fixed: five chords were documented and did not exist. `Ctrl+K d`, `y`, `w`,
  `o` and `e` - definitions, dependencies, save, open and write - were listed in
  the keymap, reachable from the palette in the documentation's telling, and
  bound to nothing at all. The features worked; there was no way to reach them.
  Found by a new test that compares the keymap document with the build in both
  directions.
- Fixed: the client's export offered `--force`, a flag that exists only on the
  command line, to someone who has no command line to type it on. The advice a
  refusal gives is now the caller's to word, so it names something the reader
  can actually do.
- Fixed: a path beginning with `~` typed into the client would have created a
  directory called `~`. There is no shell behind that prompt, so the expansion
  is now done here.
- A saved query cannot be named after a device Windows reserves. `CON.sql` opens
  the console rather than a file there, so it is refused everywhere: a saved
  query is meant to travel between platforms.
- `Ctrl+K e` writes the rows on screen to a file. Before it does, it says how
  many rows that is and, when the result was truncated or a filter is on, what
  the file will not contain and how to get all of it. It writes through the same
  machinery a scripted export uses, so the file lands complete or not at all and
  never replaces one that is already there.
- Saved queries. `Ctrl+K w` writes the buffer to a named file and `Ctrl+K o`
  finds one by name and opens it. They are ordinary `.sql` files in the
  directory `config paths` has advertised since the first release and nothing
  had ever written to: openable in any editor, keepable in a repository,
  readable by `psql`. A name is checked before it reaches the filesystem - no
  separators, no `..`, no control characters - so a name is always a name and
  never a path.
- `ignatius config init` writes a starter configuration file: every default,
  written out with the parts worth knowing about as comments, an example profile
  and an example key binding, both commented so a first run connects to nothing
  by surprise. It refuses to replace a file that already exists without
  `--force`. A test parses the template and compares it with this build's
  defaults, so the file handed to someone is always one this build accepts and
  always describes what it actually does.
- Named connections. A `[profiles]` table in `config.toml` says where a database
  is and how it is classified; `connect @orders-prod` or `--profile orders-prod`
  uses it. The point is not the typing saved but the classification remembered:
  `environment = "production"` written down once means the write guard applies
  every time, without anyone having to remember the flag on the day it matters.
  Flags still win over the profile, and a profile can only make a session safer.
  A profile that tries to hold a password is refused by name, with the routes
  that do exist, and the value is never repeated back.
- When the server asks for a password and none was found, the client asks back
  instead of only reporting it, in both surfaces: a masked field in the
  full-screen client, and an unechoed line in plain mode. Neither asks a pipe:
  the question needs a terminal at both ends, because a script that hangs
  waiting for something nobody can type is worse than one that fails. The field shows how many characters have been
  typed and nothing else; what is typed goes into one connection attempt and is
  dropped with it, and is kept in no file, no configuration and no history. Its
  `Debug` prints `<hidden>`, so a panic or a test failure cannot spill it. A
  connection failure that is not about credentials asks nothing, because a
  password cannot fix a firewall.
- Key bindings can be replaced from `config.toml`. Naming an action removes its
  defaults, so the file is the whole answer for it. An action name this build
  does not know, a key it cannot read, and two actions on one key are all errors
  with what to do about them, reported before the terminal is taken: a file whose
  purpose is to say what the keyboard does must not hold a line that quietly does
  nothing.
- `Ctrl+K y` answers "what breaks if I drop this". It lists what an object is
  used by and what it depends on, in both directions, with the reason for each
  edge, and choosing one puts its quoted, qualified name where SQL is written.
  It follows the two edges PostgreSQL actually records - view rewrite rules and
  foreign keys - and says so where the answer is read, because what a function
  body reads is not recorded anywhere and a dependency list people trust has to
  admit what it cannot see.
- The object tree gets a connection of its own, so a long query can no longer
  delay it. It is opened from the same resolved target as the session, so it
  reaches the same server by the same route with the same credentials and the
  same protection; the two deliberate differences are visible on the server, in
  `pg_stat_activity`: its `application_name` says it is the tree, and the
  session is read-only, because reading the catalogue is all it does. If a
  second connection cannot be opened - a connection limit, a pooler - the tree
  shares the session's and the header says so.
- Indexes appear under the relation they belong to, after its columns, and the
  extensions installed in the database sit at the root of the tree beside the
  schemas rather than inside one of them. Opening a relation now asks for its
  columns and its indexes together, so the node fills in one step.
- `Ctrl+K d` shows what an object actually is. A view, an index and a function
  are rendered by PostgreSQL itself, so what is shown is what will run; a table
  is assembled from its columns, constraints and indexes, and the panel says
  which of the two you are reading rather than passing a description off as a
  script. It is coloured by the same lexer that colours the editor, scrolls, and
  is safe for an object named to break a client that interpolates identifiers.
- A filter over the result rows, on the same key that filters the object tree.
  It narrows what is drawn and nothing else: the row numbers stay the rows' own,
  the inspector and the expanded view follow the selection to the real row, and
  the count says what was searched - `matching 3 of 10000 retained rows, of
  200000 returned`. A filter over a truncated result never implies it searched
  what was never received.
- A statement history, kept on this machine and nowhere else. `Ctrl+K s` searches
  what has run and puts a statement back in the editor; `ignatius history list`
  prints it; `ignatius history clear --yes` deletes it. A statement that mentions
  a credential is never written to it, recording can be paused for a session with
  `Ctrl+K v` or `--no-history` and switched off entirely with
  `history.enabled = false`, and a session that keeps no record says so in its
  header. Scripted `query` runs are not recorded at all.
- Syntax colouring in the editor: keywords, string and dollar-quoted literals,
  numbers, comments, quoted identifiers and `$1` placeholders. It shares the
  statement lexer's quoting rules rather than having its own, so what is
  coloured as a string is what will be sent as one. A bar in the gutter marks
  the statement `Ctrl+T` would run, so which one that is no longer has to be
  guessed. All of it is decoration: with colour off, the buffer reads the same.
- A real editor for the SQL buffer. The cursor moves up and down with a
  remembered column, to the start and end of a line or the buffer, by word, and
  by a screenful of whatever the pane can actually show. Delete works forwards,
  backwards and by word. There is undo and redo, one word at a time, including
  for text loaded over the buffer. A new line keeps the indentation of the one
  it left, and the window follows the cursor through a buffer of any length.
- Two ways to read a value the grid can only abbreviate. `Ctrl+K x` lays the
  selected row down the screen, one column per line, the way `psql`'s `\x`
  does, so a thirty-column row is readable on an eighty-column terminal. Enter,
  or `Ctrl+K i`, opens the selected cell in full: what the value is in words,
  every character of it wrapped and scrollable, and the line breaks the value
  actually has. It is the one place SQL NULL, an empty string and the text
  `NULL` are told apart by reading rather than by knowing the convention.
- The help overlay now lists the chords as well as the direct keys, and every
  chord is reachable by name from the command palette.
- A plain, line-oriented client behind `--plain`: no alternate screen, no raw
  mode, no cursor addressing, and nothing that only makes sense to an eye. It
  works in `TERM=dumb`, stays in the scrollback, and can be driven by a pipe.
  The prompt carries the database, the production marker and the transaction
  state as words, and a write to production is confirmed in words too.
- Transaction state, read from the server after every execution rather than
  inferred from the statements sent. It sits in the status line, and a failed
  transaction takes over the results pane to say that nothing else will run
  until ROLLBACK ends it.
- Production-aware safety. A connection classified as production holds back
  anything that is not a read until it is confirmed: `--allow-write` in a
  script, a prompt in the client, and the database's own name typed out for a
  statement that destroys data. The prompt states that the judgement is advisory
  and that database permissions are the real control.
- `--read-only`, which asks PostgreSQL to refuse writes for the session. That is
  enforced by the server rather than guessed at from the SQL.
- Streaming export with `--output`. Rows go from the wire to the file without
  passing through memory: 200,000 rows exported in 13 MB of resident memory.
  An export writes to a `.partial` file and only moves it into place when it is
  complete, never replaces an existing file without `--force`, and on
  interruption keeps what it wrote and says how many rows that was.
- Password files in PostgreSQL's `.pgpass` format, including wildcards, escapes
  and first-match-wins ordering, so a password need never appear on a command
  line. A file that others can read is refused, with the `chmod` that fixes it.
- Service files in `pg_service.conf` format, selected by `service=` or
  `PGSERVICE`, so an existing shared setup works here unchanged. An unknown
  service name lists the ones that exist.
- An object tree: schemas, their object groups with counts, the objects
  themselves, and the columns of relations with type, nullability and primary key
  membership. Children load when a node is opened, and a node waiting for an
  answer says so.
- A command palette over both commands and database objects, matching by
  subsequence so three characters find what you meant. Choosing an object inserts
  its schema-qualified, quoted name where SQL is written.
- A chord popup: `Ctrl+K` lists every key that can follow it, and nothing is on a
  timer.
- Breadcrumbs to the selected object, icons for every object kind, and a filter
  over the tree.
- A visual system with three glyph tiers: ASCII, Unicode, and an opt-in Nerd Font
  tier with icons. Icons decorate words rather than replacing them, so `--plain`
  loses decoration and no meaning.
- Result grid with row numbers, alternating row backgrounds, a scroll indicator,
  and right alignment for values that read as numbers.
- A visible editor caret and line numbers.
- A live activity indicator while a statement runs: a spinner, the elapsed time,
  and a heartbeat meter that shows time passing rather than progress, because
  PostgreSQL reports no progress for a running statement.
- `ui.reduced-motion` and `--glyphs`, so both decoration and motion are the
  user's choice.
- Full-screen PostgreSQL client with a SQL buffer and a result grid, opening on a
  useful starter query rather than a blank screen.
- Scriptable `query` command with table, CSV, TSV, JSON, NDJSON and Markdown
  output, documented exit codes, data on stdout and diagnostics on stderr.
- `connect --check`, which tests a target stage by stage: address resolution,
  TCP, PostgreSQL, TLS and session facts.
- `doctor` with human and JSON output, and a next action for every check that is
  not passing.
- `config paths`, `show`, `validate` and `migrate --dry-run`, with atomic writes
  and a backup before any migration.
- Generated completions for zsh, bash, fish and PowerShell.
- Dark, light and high-contrast themes, plus `NO_COLOR`, `--plain` and ASCII
  presentations.
- Statement cancellation through PostgreSQL's own cancellation request.

### Improved

- A server that refuses TLS now exits with the TLS code rather than the
  connection code. The network worked; the answer was no.
- A server that requires a password when none was supplied now exits with the
  authentication code rather than the connection code, and points at the
  password file as the safer route.
- Ctrl+C during a non-interactive query asks the server to cancel and returns the
  cancellation exit code, instead of killing the process mid-statement.
- The advertised run keys are `Ctrl+R` and `Ctrl+T` rather than `F5` and `F9`.
  Function keys are routinely claimed by the operating system or an assistant
  before a terminal program sees them. `F5` and `F9` remain bound, `Ctrl+Enter`
  is bound where the terminal can distinguish it, and help gains `Ctrl+G`.

### Security

- `sslmode=verify-ca` is implemented: the certificate chain is checked and the
  host name deliberately is not, for the setups where a trusted certificate is
  presented under a name that will not match. It is never described as
  verify-full.
- Client certificates are supported through `sslcert` and `sslkey`. Half a
  client certificate is refused rather than silently ignored.
- An explicit `sslrootcert` replaces the system trust store rather than adding
  to it, which is what pinning an internal authority is supposed to mean.
- Every transport claim is now tested against a server that really speaks TLS,
  rather than asserted: verify-full succeeding on a matching name, refusing a
  mismatch, verify-ca accepting that same mismatch, an untrusted chain being
  refused, and a client certificate authenticating without a password.
- Catalogue queries bind every object name as a parameter rather than
  interpolating it. An object name is attacker-controlled input the moment anyone
  can create a table, and a fixture named to exploit that is part of the test
  suite.
- Object names inserted into the editor are quoted, so a hostile name cannot
  alter the statement it is pasted into.
- Objects the current role cannot read are listed and marked rather than hidden
  or fatal, because the catalogue is readable when the contents are not.
- The TLS state shown is read back from the server through `pg_stat_ssl` rather
  than assumed from the requested `sslmode`, and is reported as unknown when it
  cannot be confirmed.
- A TLS failure is never retried without TLS.
- Security-relevant connection parameters this build does not implement,
  including `sslcrl`, `channel_binding` and `gssencmode`, fail the connection
  rather than being silently ignored.
- Control characters in database values and identifiers are escaped before
  display, so a hostile value cannot emit terminal control sequences.
- Passwords are held in types that do not print themselves, and all displayable
  text passes through one redaction implementation.

### Known limitations

- Statement classification reads leading keywords only. `SELECT wipe_all()` is
  classified as a read, because it is a `SELECT`. It is a usability feature, not
  a security boundary, and every place it appears says so.

- Windows and Linux build and pass their applicable CI suites, but the
  full-screen client has not been used there by hand. Warp rendering, live
  resize, VoiceOver, NVDA and Windows ConPTY restoration are also unverified.
- PostgreSQL 14, 16 and 18 are exercised in CI and 18.4 locally on macOS.
  Versions 15 and 17 are inside the supported window but have no recorded
  server-backed run.
- Built-in Entra, AWS and Google Cloud token commands have no live cloud
  database evidence. The provider mechanism is proven against the disposable
  TLS server; the built-in command transcriptions remain unverified on their
  own services. Windows-native `az` and `gcloud` command discovery also remains
  unverified.
- GSSAPI, Kerberos and Windows SSPI are unsupported by decision. An OS
  credential store is rejected by ADR-0011; supported credential routes are a
  password file, environment injection, the connection string and the prompt.
- Copying uses opt-in OSC 52 only. The client cannot verify terminal acceptance,
  read or clear the destination clipboard, and the terminal, SSH path, or
  multiplexer may observe or retain the value.
- The driver reports a row count rather than the full command tag, so the
  interface says "3 rows affected" rather than "INSERT 0 3".
- `--output` supports csv, tsv, ndjson and explicit `insert` output. json,
  markdown and table need the whole result before the first byte is correct, so
  they are refused for streaming rather than quietly buffering the result they
  were meant to avoid holding. INSERT still requires `--insert-table` and a
  review before execution.
- Release archives, manifests and evidence gates have a non-publishing workflow
  contract only. No hosted candidate run is retained, and nothing is signed,
  notarised or published.
