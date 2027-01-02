# Keymap

The authority is `src/ui/keymap.rs`; this document mirrors it. Bindings are data,
checked for conflicts by a test, and listed in help at runtime.

The first-frame copy, contextual footer and command palette use a read-only
snapshot of the active keymap. The footer shows at most
six in comfortable density and four in compact density, using complete
action/key pairs, selected for the current focus and state. A configured key
therefore replaces the default everywhere discovery names that action; the
command palette remains the route to actions that do not fit in the footer.

With mouse capture off, the idle workbench footer reserves room for **Palette**
after status and transaction state, including at 40x8 when the whole pair fits.
It tries configured direct keys in order, then a working chord. The search path
yields if it would crowd the hint. Active queries, overlays, filters and
transient notices keep their usual footer priority.

While a query is running, the workbench shows a complete active **Cancel**
key beside status and transaction state. At 40x8 the search path yields to a
fitting alias. If the footer is full, find **Cancel** on a pane border. Once
the request is pending, the status reports **Cancellation requested**.
If PostgreSQL disconnects during the statement, the workbench reports the
connection loss and unknown outcome. Use the displayed detail key to see any
SQLSTATE delivered by PostgreSQL. Closing the diagnostic leaves the completed
part of the batch available in Results.

Help lists every active binding/chord with wrapped labels and descriptions.
Up/Down, PageUp/PageDown, Home/End and Ctrl+Home/Ctrl+End scroll within it.
Its fixed rail names the active keys, close route, position and searchable
command palette. Esc, Enter or the help key closes only help. Text, paste and
editing/navigation keys cannot change covered SQL; other explicit commands
close help before using their usual handler. Direct theme switches preserve
the current input/overlay owner instead of acting through it. A palette or chord
prefix can cover help and return to the same position; pane chords retain their modal
no-op rule. Help opened from an inspector covers that inspector until dismissed.
Opening help or resizing starts at the top. Space bindings are written as
`Space`, including `Ctrl+Space`.

Choose **Tune preferences** from the command palette to reopen the Studio
Tuner. Use `1` through `4` to jump to a step, `Tab` to cycle steps, and the
arrow keys to review choices. On the Review step, `Enter` saves the displayed
`[ui]` patch when it fits. `Esc` selects built-in defaults on first run and
reports whether they were saved. On later visits, `Esc` cancels the preview.
The tuner shows the active bindings for these actions and keeps Quit
available while a save is pending.

| Key | Action | Advertised |
| --- | --- | --- |
| `Ctrl+R` | Run the whole buffer | Yes |
| `Ctrl+T` | Run the statement at the cursor | Yes |
| `F6` | Refresh the retained result | Yes |
| `Ctrl+Shift+R` | Refresh the retained result in terminals with enhanced modifier reporting | No |
| `Ctrl+K`, then `q` | Format the SQL buffer | Yes |
| `Ctrl+Shift+F` | Format the SQL buffer in terminals with enhanced modifier reporting that do not keep the key for their own search | No |
| `Ctrl+C` | Cancel the running statement | Yes |
| `Ctrl+Q` | Quit | Yes |
| `F1` | Show or hide help | Yes |
| `Ctrl+P` | Open the command palette | Yes |
| `Ctrl+K`, then `Space` | Show schema completion | Yes |
| `Ctrl+Space` | Show schema completion when the terminal sends it | No |
| `Ctrl+B` | Show or hide the object tree | No |
| `Ctrl+K` | Start a chord and list what follows it | No |
| `Ctrl+Enter` | Run the whole buffer, where the terminal can distinguish it | No |
| `F5` | Run the whole buffer | No |
| `F9` | Run the statement at the cursor | No |
| `Ctrl+G` | Show or hide help, when F1 is unavailable | No |
| `Tab` | Move focus between panes | No |
| `Esc` | Dismiss help, then the current error | No |
| `Ctrl+D` | Expand or collapse error detail | No |
| `Up` `Down` `Left` `Right` | Move within the focused pane | No |
| `Enter` | Insert a line break in the editor, keeping the local line ending and indentation | No |
| `Home` `End` | Start and end of the line | No |
| `Ctrl+Home` `Ctrl+End` | Start and end of the buffer, or the first and last row | No |
| `Ctrl+Left` `Ctrl+Right` | Move a word | No |
| `Alt+Left` `Alt+Right` | Move a word, where the terminal sends Alt for it | No |
| `PageUp` `PageDown` | Move by what the pane can show | No |
| `Delete` | Delete the character or line break after the cursor | No |
| `Ctrl+W` `Alt+Backspace` | Delete the word before the cursor | No |
| `Ctrl+Z` | Undo | No |
| `Ctrl+Y` | Redo | No |
| `Ctrl+F` | Find in the SQL buffer | No |
| `Ctrl+H` | Find and replace in the SQL buffer | No |
| `F3` | Jump to next find match | No |
| `Shift+F3` | Jump to previous find match | No |
| `Ctrl+/` | Toggle `--` line comment | No |
| `Ctrl+Shift+D` | Duplicate the current line in terminals with enhanced modifier reporting. Elsewhere use the command palette, or bind `duplicate-line` | No |
| `Alt+Up` `Alt+Down` | Move the current line up or down | No |
| `Ctrl+L` | Jump to a line number | No |
| `Backspace` | Delete the character or line break before the cursor | No |
| `Enter` | Use what is selected: a line break, an object's name, or a confirmation | No |
| `/` | Filter what is in front of you: the rows when the results have focus, the object tree otherwise | No |
| Any printable key | Type into the editor | No |

The filter of the object tree finds schemas, objects and extensions by name, also in the groups
that are closed. It reads up to 50 of those groups, with up to 10,000 objects, and opens none.
Beyond that the filter line says how many groups are unread. Each new filter goes on with
those, and then reads again the groups that were read longest ago. After SQL that may have
changed the objects, an empty answer says so and names the key that reloads the tree. Columns
are found in the tables that you opened.

The caret and mouse treat a CRLF pair as one line break. Enter and Duplicate
line use the current line's ending, or the preceding one at the end of the
buffer. An empty new draft uses LF. Move line reports a conflict if the move
would join a literal CR to an LF line break.

The palette's **Server notice retention** entry opens a read-only snapshot of
client omission/shortening/abandoned-delivery counts. Page keys and Home/End
scroll locally using the active snapshot labels. Esc closes without
acknowledgement. Enter/Activate explicitly acknowledges only that captured
snapshot and closes; new loss remains pending, and unusable geometry refuses
acknowledgement. Cancel closes this reader without acknowledgement and requests
cancellation through the existing query recovery path when one is running.
Palette cancel/empty choice returns to the same snapshot/offset. Reading and
paste never edit covered SQL; protected prompts/reviews keep higher ownership.
No new mandatory binding or configuration name is introduced.

The palette's **Session / Switch theme** entry is always available, including
without a direct key and while a query is running or cancellation is pending.
It cycles dark, light, high-contrast, field-industrial, material, atelier, paper, custom when a
validated `[theme]` exists, then dark. The choice lasts for the session; it does not write configuration,
reconnect or repeat SQL. Configure the optional `switch-theme` action under
`[keys]`; the single palette row lists the active aliases. Direct keys preserve
prompts, reviews, filters, help, inspectors, palettes and pending chord prefixes.
Choosing the palette entry follows the existing parent-close policy; cancelling
or choosing no match returns to the same help/notice position.

## Chords

`Ctrl+K` opens a popup listing every key that can follow it. Nothing is on a
timer: a popup that disappears while being read is worse than one that waits.
`Esc` closes the guide. The configured quit key, `Ctrl+Q` by default, exits
while the guide is open.

In a terminal that is too short for every key, the lower border says which rows are
shown, such as `Rows 1-22 of 59`. `Up`, `Down`, `PageUp`, `PageDown`, `Home` and `End`
scroll the guide, and every second key still works at once, shown or not.

A key whose prerequisite is missing says in the footer what it needs, such as
`Select an object in the tree first.` These are the words that the command palette
shows beside the same command.
Shrinking below 40 columns or 8 rows clears the chord and shows the minimum
size. The quit key works on that warning. Resize to open another chord.

| After `Ctrl+K` | Does |
| --- | --- |
| `Space` | Show schema completion |
| `,` | Shrink the sidebar or editor share |
| `.` | Grow the sidebar or editor share |
| `z` | Zoom the focused pane or restore the layout |
| `b` | Show or hide the object tree |
| `p` | Open the command palette |
| `n` | Choose a connection |
| `g` | Open result grid controls when Results has focus |
| `[` | Narrow the selected result column by 2 cells |
| `]` | Widen the selected result column by 2 cells |
| `l` | Show the estimated query plan |
| `a` | Measure the query plan (executes the statement) |
| `f` | Filter the object tree |
| `r` | Reload the object tree |
| `h` | Show or hide help |
| `x` | Expand the selected row down the screen |
| `i` | Inspect the selected cell |
| `s` | Search the statements that have run |
| `d` | Show the selected object's definition |
| `y` | Show what depends on the selected object |
| `w` | Save the buffer as a named query |
| `o` | Open a saved query |
| `e` | Write the rows on screen to a file |
| `v` | Pause or resume recording statements |
| `c` | Copy the selected result value |
| `u` | Generate a reviewed UPDATE from the selected cell |
| `q` | Format the SQL buffer |
| `m` | Open the schema ER diagram |
| `j` | Open the server activity and locks dashboard |
| `t` | Open the roles, privileges, and RLS auditor |
| `k` | Open the schema diff and migration designer |
| `<` | Open the data import wizard |
| `(` | Open the routine runner and profiler |
| `>` | Open maintenance operations and pub-sub monitor |
| `%` | Open query performance and stat forensics |
| `^` | Open index advisor and bloat forensics |
| `&` | Open transaction, WAL, and checkpointer observability |
| `*` | Open connection pool and pgbouncer telemetry |
| `)` | Open data masking and anonymization rules |
| `|` | Open cross-database copy and sync pipelines |
| `+` | Open synthetic test fixture generator |
| `=` | Create new SQL editor buffer |
| `-` | Close current SQL editor buffer |
| `}` | Switch to next SQL editor buffer |
| `{` | Switch to previous SQL editor buffer |
| `\` | Toggle editor buffer split mode |
| `;` | Open snippet and scratchpad library |
| `!` | Lint the active SQL buffer |
| `#` | Open logical replication and slots manager |
| `@` | Open server config, HBA, extensions, and FDWs |
| `:` | Stop active psql watch loop |
| `_` | Open live data browser and batch CRUD |
| `/` | Open extended EXPLAIN and A/B plan diff |
| `$` | Open result profiler and HTML/Parquet export |
| `'` | Run query latency benchmark and A/B suite |
| `"` | Inspect schema snapshot and drift guard |
| `?` | Open interactive SQL Markdown runbook |
| `9` | Pin or unpin the active buffer |
| `0` | Rename the active buffer |

The crash-recovery capsule adds two contextual chords for as long as it is on
screen: `Ctrl+K r` restores the recovered buffers and `Ctrl+K d` discards the
journal. At every other time those letters keep their ordinary chord meanings,
`r` reloads the object tree and `d` shows the selected object's definition. The
capsule is the only surface that advertises the contextual pair, and the
bindable names `restore-session` and `discard-recovery` remain available for an
explicit configuration binding. In a pane too narrow for the full hint the
capsule shortens `Ctrl+K` to `^K`, then to `r/d` in the narrowest panes; the
count and the two choices stay visible until the pane cannot hold them at all.
When another workbench owns the recovery slot, the editor title warns you to
save drafts and the ordinary chord meanings apply. If a discard fails, the
capsule stays open so `Ctrl+K d` can retry and `Ctrl+K r` can still restore.

When Results has focus, `Ctrl+K c` asks before sending the selected text cell
through the terminal. A NULL, disabled transport, stale selection, or value
over the copy limit is explained without sending anything. The printable `c`
remains editor input everywhere outside the chord.

With the workbench active, `Ctrl+K m` opens the interactive schema ER diagram
overlay for the active database and schema, rendering tables, primary/foreign
keys, cardinality markers, and neighbourhood-focused subgraphs. The printable `m`
remains ordinary editor input outside the chord.

With an object selected in the sidebar, `Ctrl+K d` (`show-definition`) opens
the Definition / DDL overlay synthesizing a deterministic PostgreSQL DDL script
from `pg_catalog`. Inside the DDL overlay, pressing `d` triggers Toggle DROP
(adding or removing `DROP ... IF EXISTS ... CASCADE;`, for a routine one for each
overload), while pressing `e` or
`Enter` triggers Load in Editor (loading the generated DDL script directly into
the SQL editor buffer as an undoable edit). Pressing `Esc` dismisses the overlay.
The printable `d` remains ordinary editor input outside the chord and overlay.
The `ignatius ddl` CLI command provides non-interactive parity.

With the workbench active, `Ctrl+K j` (`server-activity`) opens the Server
Activity & Locks Dashboard overlay, displaying real-time telemetry from
`pg_stat_activity` and `pg_locks`. Inside the overlay:
- `Up` / `Down` navigates and selects active backend processes.
- `l` toggles between the flat Active Backends table and the hierarchical Lock Blocker Tree (`LocksTree`).
- `r` explicitly refreshes the live snapshot without closing the overlay.
- `c` or `Enter` prepares a reviewed statement that calls `pg_cancel_backend` for the selected session, only if it still runs the same statement, and loads it into the SQL editor buffer (undoable via `Ctrl+Z`, zero hidden writes).
- `x` prepares a reviewed statement that calls `pg_terminate_backend`, only if the PID still belongs to the same session, and loads it into the SQL editor buffer (undoable via `Ctrl+Z`, zero hidden writes). Running it on a production connection asks first.
- `Esc` closes the overlay without side effects.
The printable `j` remains ordinary editor input outside the chord and overlay.
The `ignatius activity` CLI command provides non-interactive parity.

With the workbench active, `Ctrl+K t` (`security-audit`) opens the Roles,
Privileges, & RLS Auditor overlay, displaying live PostgreSQL security posture
from `pg_roles`, `pg_tables`, `pg_policy`, and `information_schema.table_privileges`.
Inside the overlay:
- `Up` / `Down` navigates and selects active roles, tables, or privilege grants.
- `s` or `1` / `2` / `3` switches between `Roles & Memberships` (`1`), `Row-Level Security (RLS)` (`2`), and `Table Privilege Grants` (`3`).
- `r` explicitly refreshes the live security audit snapshot without closing the overlay.
- `e` or `Enter` loads reviewed remediation / role / grant SQL (`ALTER TABLE ... ENABLE ROW LEVEL SECURITY`, `CREATE POLICY` for a table without a policy, `ALTER POLICY` for each one that exists, `ALTER ROLE`, `GRANT` / `REVOKE`) into the SQL editor buffer as an undoable edit (`Ctrl+Z`), with zero hidden writes. The `CREATE POLICY` is a starting point: it restricts nothing until you replace its two `true`.
- `Esc` closes the overlay without side effects.
The printable `t` remains ordinary editor input outside the chord and overlay.
The `ignatius audit` CLI command provides non-interactive parity.

With the workbench active, `Ctrl+K k` (`schema-diff`) opens the Schema Diff,
Table Designer, and Migration Generator overlay, providing dual-environment schema
comparisons and live visual table blueprint drafting. Inside the overlay:
- `Up` / `Down` or `k` / `j` navigates diff rows or table designer columns.
- `Tab` or `s` or `1` / `2` / `3` switches between `Schema Diff` (`1`), `Table Designer` (`2`), and `Migration SQL` (`3`).
- `r` explicitly refreshes the live schema diff snapshot.
- `e` or `Enter` loads the generated `BEGIN; ... COMMIT;` migration script or Table Designer DDL into the SQL editor buffer as an undoable edit (`Ctrl+Z`), with zero hidden writes.
- `Esc` closes the overlay without side effects.
The script changes the source schema (`a`) into the shape of the target schema (`b`).
The printable `k` remains ordinary editor input outside the chord and overlay.
The `ignatius diff` CLI command provides non-interactive parity.

With the workbench active, `Ctrl+K <` (`import-data`) opens the Bulk Data Import
Wizard overlay, providing interactive source file preview, column mapping, and
transactional bulk data loading via PostgreSQL's streaming `COPY ... FROM STDIN`
protocol. It imports into the table selected in the object tree, and does not open
without one. Inside the overlay:
- `Tab` or `s` or `1` / `2` / `3` cycles between `Source File` (`1`), `Column Mapping` (`2`), and `Review & Run` (`3`).
- `Up` / `Down` or `k` / `j` navigates columns in the mapping grid.
- `Space` toggles whether a column is imported or skipped.
- `d` toggles dry-run mode (runs inside a transaction followed by immediate rollback).
- `f` takes the path of another file and previews it. It starts with `<table>.csv` in the
  folder where you started Ignatius. `~` is your home folder.
- `r` reloads the file preview and sample rows.
- `e` loads the generated `COPY` SQL statement directly into the SQL editor buffer.
- `Enter` executes the import in Step 3 or advances to the next step.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius import`, `ignatius export`, `ignatius backup`, and `ignatius restore` CLI subcommands provide non-interactive parity.

With the workbench active, `Ctrl+K (` (`routine-runner`) opens the PL/pgSQL
Routine Runner and Profiler overlay, providing routine signature discovery from
`pg_proc`, argument values that PostgreSQL checks against each parameter's type,
safe test harness execution inside transactional savepoint rollback (`BEGIN; SAVEPOINT ...; ROLLBACK;`),
multi-set tabular result rendering, notice capture (`RAISE NOTICE`), and
`plpgsql_check` / static analysis profiling. Inside the overlay:
- `Tab` or `1` / `2` / `3` cycles between `Routines` (`1`), `Arguments & Run` (`2`), and `Profiler` (`3`).
- `Up` / `Down` or `k` / `j` navigates routines in Step 1, arguments in Step 2, or scrolls the profile report in Step 3. The routine list follows the selected routine and shows its position, such as `Routines (17 of 240)`. Scrolling the report does not move the list.
- `v` types a value for the selected argument in Step 2, starting from the text it already has. Every printable key then goes into the value, and so does a paste. `Enter` keeps the value and `Esc` discards what was typed; neither runs the routine. The value is sent exactly as typed, so quotes are part of it, and an empty value is an empty text.
- `n` sets the selected argument to `NULL`. `u` unsets it, so the parameter's default applies. An argument with neither a value nor a default reads `not set, sends NULL`.
- When a parameter has a polymorphic type such as `anyelement` and nothing says which type is meant, Step 2 says that the call cannot run, and `r` sends nothing. `e` loads the call into the editor, where the value can be given a type, such as `5::integer`.
- Selecting another routine clears the values. The routine and its values cannot change while a request is running.
- `s` toggles savepoint rollback protection.
- `r` or `Enter` executes the selected routine. With rollback off on a `prod` connection it opens a review first and needs the exact database name typed. With rollback off it runs on your own session, so it is refused while a statement or transaction is open there, or when the session is read-only.
- Returned rows are shown like the arguments: each value is in quotes and `NULL` is not, so `NULL`, `''` and `'NULL'` are three different results. The notices follow them, each with its detail and hint. An ellipsis marks a line that is too long, and the last line counts those that do not fit.
- `Ctrl+C` cancels a running call that has rollback off. The overlay stays open until that call ends.
- `p` runs the routine profiler on the selected overload. Its sample call runs with rollback on and uses the values set in Step 2, and the default or `NULL` for a parameter without one. The report shows that call and lists its notices. Setting another value clears the report. When that call fails, the screen says so and why. `Engine` names the analyzer the findings came from, and a line below it says when `plpgsql_check` failed or found nothing. A finding on a trigger function names the tables and triggers it came from.
- `e` loads the routine invocation SQL into the SQL editor buffer as an undoable edit (`Ctrl+Z`).
- `Esc` closes the overlay without side effects.
The scriptable `ignatius run-routine` and `ignatius profile-routine` CLI subcommands provide non-interactive parity.

With the workbench active, `Ctrl+K >` (`maintenance-ops`) opens the Maintenance
Operations and Pub/Sub Monitor overlay, providing dedicated pub/sub monitoring for
`LISTEN` and `NOTIFY`, maintenance execution for `VACUUM`, `ANALYZE`, `REINDEX`,
and `CLUSTER` with lock level estimation (`AccessExclusiveLock` vs `ShareUpdateExclusiveLock`),
a review before a locking operation on production, and real-time progress telemetry from
`pg_stat_progress_vacuum`, `pg_stat_progress_cluster`, and `pg_stat_progress_create_index`.
Inside the overlay:
- `Tab` or `1` / `2` / `3` cycles between Pub/Sub Monitor (`1`), Maintenance Runner (`2`), and Live Progress Telemetry (`3`).
- `Up` / `Down` or `k` / `j` navigates notification stream records or active telemetry rows. In the Maintenance Runner they scroll, as `PageUp`, `PageDown`, `Home` and `End` do. When rows are hidden, the bottom border says which are shown, such as `Rows 1-13 of 640`.
- `t` in the Maintenance Runner opens a prompt for the table to maintain, as `name` or `schema.name`. The Maintenance Runner starts from the table, partitioned table or materialized view selected in the Object Tree. A name is taken as typed, so case matters, and a name holding a dot needs double quotes. A name that cannot be read stays in the prompt with the reason. An empty name clears the target, and then nothing runs.
- `d` chooses the whole database. It is never the result of an empty or missing name. `REINDEX` here works on one table, so it refuses the whole database.
- `v` cycles through maintenance operations (`VACUUM (VERBOSE, ANALYZE)`, `VACUUM FULL`, `ANALYZE`, `REINDEX CONCURRENTLY`, `REINDEX`, `CLUSTER`).
- `t` on the Pub/Sub Monitor opens a prompt for the channel, which starts as `events`. It is taken as typed, so case matters. You can listen on one channel, then name another.
- `l` issues `LISTEN` on that channel.
- `u` issues `UNLISTEN` on it and says when that fails. `Active Channels` is what the server says the connection listens on, a `LISTEN` typed in the editor included. `r` reads it again.
- `n` dispatches `NOTIFY` on that channel, with an empty payload. On a production connection it sends nothing and says so: run `NOTIFY` in the editor, which asks first.
- `r` or `Enter` executes the maintenance operation or polls notifications. On a `prod` connection, `VACUUM FULL`, `REINDEX` and `CLUSTER` open a review first and need the exact database name typed. The `Production Guard` line says whether the next run asks.
- `Ctrl+C` asks PostgreSQL to cancel the running maintenance command. Maintenance runs on the query connection, so the overlay stays open until the server answers. Live Progress Telemetry still refreshes meanwhile.
- The `Time Limits` line shows the `statement_timeout` and `lock_timeout` that PostgreSQL reports for the query connection, and `transaction_timeout` when it is set. They are read each time the tab is opened.
- `e` loads the generated maintenance SQL into the SQL editor buffer as an undoable edit (`Ctrl+Z`).
- `r` on the Pub/Sub Monitor shows all that the connection still holds, each notification once. It holds the newest 500, and the screen says how many older ones were dropped.
- `c` clears the notifications that the screen has read. One that arrived since is shown.
- `Esc` closes the overlay without side effects, once no maintenance command is running.
The scriptable `ignatius listen`, `ignatius notify`, and `ignatius maintain` CLI subcommands provide non-interactive parity.

With the workbench active, `Ctrl+K %` (`query-performance`) opens the Query
Performance and `pg_stat_statements` Forensics overlay, providing aggregate
cache hit ratios, execution duration distributions (min, max, mean, stddev),
per-query block I/O statistics, dynamic ranking by total time, mean time, calls,
rows, or cache hit ratio, and safe stat reset. Inside the overlay:
- `Up` / `Down` or `k` / `j` navigates the ranked query list.
- `m` sorts by mean execution time.
- `t` sorts by total execution time.
- `c` sorts by total calls.
- `r` sorts by returned rows.
- `h` sorts by cache hit ratio (ascending, highlighting worst cache performers).
- `e` loads the selected normalized SQL query into the SQL editor buffer as an undoable edit (`Ctrl+Z`).
- `!` prompts to reset `pg_stat_statements` statistics (`SELECT pg_stat_statements_reset()`).
- `Esc` closes the overlay without side effects.
The scriptable `ignatius profile-queries` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K ^` (`index-advisor`) opens the Index Advisor
and Bloat Forensics overlay, providing catalog analysis of duplicate and prefix-covered
indexes, B-tree bloat estimation and unindexed foreign key detection. It also says
whether the HypoPG extension is installed, but no key tests a hypothetical index yet.
An index that enforces something is never suggested for removal. Inside the overlay:
- `1`, `2`, `3` switch between tabs (`Redundant & Unused`, `B-Tree Bloat`, `Unindexed FKs`).
- `Up` / `Down` or `k` / `j` navigates the findings in the active tab.
- `e` loads the remediation SQL (DROP, REINDEX, or CREATE INDEX) into the editor buffer as an undoable edit (`Ctrl+Z`).
- `c` copies the remediation SQL to the clipboard via OSC 52.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius index-advisor` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K &` (`wal-observability`) opens the Transaction,
WAL, and Checkpointer Observability cockpit, presenting real-time checkpointer cadence,
write-ahead logging generation velocity, database commit/rollback ratios, transaction
ID (XID) freeze horizons, and streaming replication standby telemetry. Inside the overlay:
- `1`, `2`, `3` switch between tabs (`Checkpoints & WAL`, `Transactions & XID Freeze`, `Replication & Standbys`).
- `Up` / `Down` or `k` / `j` navigates items in the active view.
- `r` refreshes the live telemetry snapshot from the catalog.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius wal-stats` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K *` (`connection-pool`) opens the Connection
Pool and PgBouncer Telemetry cockpit, presenting live pool allocations, client wait
queues, server connection saturation, and blocked client forensics. Inside the overlay:
- `1`, `2`, `3` switch between tabs (`Pool Allocations & Queues`, `Server Connections & Saturation`, `Client Wait Forensics`).
- `Up` / `Down` or `k` / `j` navigates items in the active view.
- `c` copies the SQL query of the selected waiting client via OSC 52.
- `r` refreshes the live telemetry snapshot from the catalog. The admin console of PgBouncer is not read.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius pool-stats` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K )` (`data-masking`) opens the Data Masking
and Anonymization Rules workbench, identifying PII candidates across tables
and columns, configuring deterministic masking transformations, and previewing
safe anonymized view DDL. Inside the overlay:
- `1`, `2` switch between tabs (`Sensitive Columns & Rules`, `Generated Masked Views SQL`).
- `Up` / `Down` or `k` / `j` navigates discovered PII columns.
- `Space` or `Enter` cycles the masking rule for the selected column, on the tab that
  lists the columns.
- `c` copies the generated masked views SQL script via OSC 52.
- `r` refreshes PII heuristics and table column candidates from the catalog.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius mask-rules` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K |` (`data-sync`) opens the Cross-Database
Copy and Sync Pipelines cockpit, inspecting table foreign key dependency graphs,
calculating Kahn topological insertion/truncation order and detecting dependency cycles.
The screen shows the plan only and copies nothing. `ignatius sync` does the copy.
Inside the overlay:
- `1`, `2` switch between tabs (`Dependency Graph & Sync Plan`, `Live Transfer Telemetry`).
- `Up` / `Down` or `k` / `j` navigates discovered tables in topological order.
- `r` refreshes foreign key dependencies and table catalogs.
- `Esc` closes the overlay without side effects.

With the workbench active, `Ctrl+K +` (`synthetic-seed`) opens the Synthetic
Test Fixture Generator cockpit, analyzing catalog metadata, column data types,
and foreign key referential integrity trees to synthesize deterministic, reproducible
mock test fixtures across tables. Inside the overlay:
- `1`, `2` switch between tabs (`Table Generator Strategies`, `Generated Fixture Preview`).
- `j`, `k`, `Up`, `Down` scroll through tables or preview records.
- `s` cycles the deterministic 64-bit seed and re-synthesizes data instantly.
- `n` cycles the target row count per table (5, 10, 25, 50, 100).
- `r` refreshes catalog metadata and re-infers strategies.
- `Esc` closes the overlay without side effects.
The scriptable `ignatius seed` CLI subcommand provides non-interactive parity.

With the workbench active, buffer chords manage the multi-tab and split SQL editor workspace:
- `Ctrl+K =` (`new-buffer`) creates a new SQL editor tab (capped at 16).
- `Ctrl+K -` (`close-buffer`) closes the current buffer, focusing the adjacent tab or resetting the lone buffer. It asks first when that would drop a draft, and the same keys again close it.
- `Ctrl+K }` (`next-buffer`) cycles to the next editor buffer.
- `Ctrl+K {` (`prev-buffer`) cycles to the previous editor buffer.
- `Ctrl+K \` (`split-buffer`) toggles dual split-buffer editing mode between `OFF`, `VERTICAL` (side-by-side), and `HORIZONTAL` (stacked).
- `Ctrl+K 9` (`pin-buffer`) pins or unpins the active buffer; pinned tabs render a pin marker and cannot be closed until unpinned.
- `Ctrl+K 0` (`rename-buffer`) opens a single-line in-TUI prompt to rename the active buffer tab for the session without writing to disk.
- From the Command Palette (or `[keys]`), `switch-buffer` opens a searchable tab switcher showing `[active]`, `[split]`, `[pinned]`, and `[unsaved]` badges plus 1-line SQL previews, `duplicate-buffer` clones the active SQL and caret into a fresh unpinned scratch tab (within the 16-tab cap), and `close-other-buffers` closes all unpinned non-active tabs cleanly.

With the workbench active, `Ctrl+K ;` (`snippet-library`) opens the persistent
scratchpad and snippet library:
- `Enter` inserts the selected snippet at the caret as one undoable edit.
  An empty snippet leaves the library open and shows a notice.
- `n` opens the selected snippet in a new editor tab. At the tab limit,
  the library keeps the selection and asks you to close a tab first.
- `Tab` cycles the category filter (`ALL`, `ADMIN`, `PERFORMANCE`, `PATTERNS`, `USER`).
- `a` captures the current editor buffer under an unused name in the configured snippet library.
- `d` reviews removal of the selected user snippet. `Enter` moves it to its
  `.removed` sibling once the full filename fits and the file still matches
  the preview. If it changed, reopen the library to review it again. A
  filename hidden by redaction offers Keep only. `Esc` keeps the file.
  Rename the moved file back to recover it.
- `j`, `k`, `Up`, `Down` navigate the snippet list.
- `Esc` closes the overlay without side effects.

The `ignatius snippet` CLI subcommand supports `list`, `show`, and `add`.

With the workbench active, `Ctrl+K !` (`lint-sql`) opens the offline SQL lint findings overlay without opening a network connection or executing SQL:
- `Up`, `Down`, `k`, `j`, `PageUp`, and `PageDown` move across findings.
- `Enter` jumps the editor caret directly to the finding's line and column and closes the overlay.
- `r` re-lints the current buffer in place.
- `Esc` closes the overlay without modifying the buffer.
The scriptable `ignatius lint` CLI subcommand provides non-interactive table, JSON, and SARIF 2.1.0 parity.

Click **Palette** in the workbench header, or **Menu** in a narrow terminal.
The default keyboard route is `Ctrl+P`. The command palette keeps the header
and footer visible. Use **Choose** on the selected match or **Close** to return.
If either key does not fit in the footer, the palette shows the available key
inside its frame. Choose **Prepare psql command** from the palette.
Search from the main palette by command or by intent, such as `list schemas`
or `repeat query`. The matching Prepare row opens the picker with that
search. To browse all choices, open Prepare by name. In the picker, start
the search with `current tab`, `current scratch tab` or `new scratch tab`
to narrow the destination.
Search by name, for example `List user tables`, or move through matches with
the arrow keys or mouse wheel. An exact listed command such as `\dt` ranks first.
Click a row to select it. Check the exact command and destination above the
matches, then press the displayed **Stage** key or double-click the row. A
standalone command uses the current empty scratch tab or a new scratch tab.
The preview tells you when you need to close a tab. For a compatible read
statement without named parameters or an existing watch directive, searching
for `\watch` puts **Append to editor SQL** first. The standalone choice
repeats the last query.
With the caret on a trailing `\watch`, **Run Statement** watches the
preceding SQL statement. With the caret on SQL, it executes the selected
statement once. **Run the whole buffer** watches all SQL before the directive.
On a PROD connection, watch requires read-classified SQL. Run the SQL by
itself to review an execution that needs production confirmation.
**Run the whole buffer** remains searchable while disconnected for local help,
timing and expanded display commands. It also stops a watch while one is
active. Use the active **Run** key or choose the command from the palette.
If Enter first detects a resize, review the new frame and press Enter again.
At 40x8, find the configured **Close** key in the footer or picker border.
With no matches, Enter keeps the filter open and Close stays available.
Choose **Arguments** in Prepare to supply an optional value before staging.
Use the key configured for `focus-next` (Tab by default) or click **Arguments**.
Use **Stage** to write the complete directive or **Cancel** to return to the
same filter and selection. An empty field uses the command's default.
Choose **Edit psql arguments** to change the pattern, display setting or
watch interval in an existing directive. The prompt selects the current
value. Type or paste one line to replace it, or clear the field to omit the
argument. A single invalid argument is selected with its correction
guidance. Use Left or Right to move to the start or end of a selection.
With the selection cleared, Left and Right move one grapheme at a time.
Home and End go to the field's ends, Backspace removes the preceding
grapheme, and Delete removes the next one. With mouse capture on, click the
value to place the caret. The same field controls work in Prepare and Save.
Use the displayed **Apply** and **Cancel** keys or click the corresponding
buttons. After a rejected paste, Stage or Apply returns once you edit the
field. Cancel stays available. An accepted Apply updates the draft as one
undoable edit. Run uses the ordinary editor action.
**Remove psql command** previews a standalone directive or trailing `\watch`.
A directive with one recoverable invalid argument can also be reviewed.
When the row shows **No psql command to remove**, Enter and double-click
keep the search open and **Close** remains available. The same controls apply
when **Remove psql command** or **Edit psql arguments** shows guidance for
repeated `\watch` tokens on one line. Use the arrow keys, page keys
or mouse wheel to reach the end of a long review. Press the displayed
**Remove command** key or click the row. Use the displayed **Keep** key
or click **Keep** to close the review with the directive in place.
The edit keeps the caret with the remaining SQL. `Ctrl+Z` or the palette's
**Undo** entry restores the directive and caret. Below 40x8, the palette pauses
on the resize warning. The configured dismissal and quit keys still work.
The idle workbench refreshes the layout from the current dimensions if a
terminal resize notification is missed.
Removal reviews wrap at terminal cell boundaries. Graphemes with no visible
cells or wider than a review row appear as Unicode escapes.

Use `Ctrl+K o` or **Open a saved query** to search and open saved SQL. At
40x8 the picker keeps room for two matches. Names that fit appear in full.
Long names keep both ends visible, and typing any part of the full name
still filters the list.
If a file changes after listing, **File changed. Reopen.** asks you to
open the list again and select the current version.
The saved-query open and removal lists keep the filter active if Enter has
no match, including while the library is loading.

The idle editor border shows the active tab's **Save default**. This is the
name prefilled by Save. After moving a saved query, an open editor copy keeps
its default. A long name can show **Save default set** until the editor has
enough width for the complete name. Save, Rename and other named prompts
show their active confirm and Cancel keys in the border. A configured
Dismiss key takes priority, with the bound Cancel key available as a
fallback. Long keys can use separate borders. If a pending Open changes
the active editor while Save is open, reopen Save from the intended tab.

An invalid name stays in the Save field with a correction hint. Use
Backspace to remove a trailing `/`, then confirm again.
Save can create an unused name or update the exact file version associated
with the tab. An occupied or changed name opens a review with its complete
filename. Enter on **Edit name** returns to the field. To overwrite, select
**Replace file** and use the displayed **Replace** control. Resize if the
filename needs more room. With mouse capture on, click **Save** or **Cancel**
in the field, or **Close** in the review.

Choose **Remove saved query** to search saved files. The review shows the
filename within the library, including its collection. Use the displayed
**Keep** key or the active **Close** key to dismiss. The compact review shows
these keys inside the panel and supports clicking **Close** when mouse capture
is on. Select **Remove** and use the displayed **Move** key once the full
filename fits. It moves the reviewed version beside the original location with
`.removed` appended. If the file changed since the preview loaded, reopen the library to
review it again. Rename the file back to recover it. Saved query names for the
Save prompt belong to their editor tabs. A filename hidden by redaction
offers Keep only.

Executing a `psql`-style backslash command in the SQL editor (`Ctrl+R` / `F5`) dispatches cleanly without spawning external shells (`\!` is refused explicitly):
- `\d`, `\d+`, `\dt`, `\dt+`, `\dv`, `\dm`, `\di`, `\ds`, `\dn`, `\du`, `\dg`, `\df`, `\dx`, `\l`, `\l+`, `\conninfo` run bounded `pg_catalog` queries into the Results grid.
- `\x [on|off]` toggles vertical expanded row display.
- `\timing [on|off]` toggles per-statement elapsed display regardless of the 200ms quiet-chrome threshold.
- `\?` / `\h` displays the offline built-in meta-command reference table in the Results pane.
- `\watch [N]` (or `SELECT ...; \watch [N]`) starts a bounded polling loop (1-3600s, up to 1000 iterations) shown as `[WATCH: Ns #k]` in the status bar; `Ctrl+K :` (`stop-watch`), `\watch stop`, `Esc`, `Ctrl+C`, query failure, or connection loss stops the loop immediately.

With the workbench active, `Ctrl+K #` (`logical-replication`) opens the Logical Replication & Slots Manager cockpit:
- `1`, `2`, `3` switch between `Slots`, `Publications`, and `Subscriptions`.
- `Up`, `Down`, `k`, `j`, `PageUp`, `PageDown` navigate entries.
- `Enter` or `g` loads reviewed DDL (`pg_drop_replication_slot`, `CREATE PUBLICATION`, `ALTER SUBSCRIPTION ... ENABLE/DISABLE`) into the active SQL editor buffer without executing automatically.
- `r` refreshes catalog state; `Esc` closes the overlay.
The scriptable `ignatius replication` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K @` (`cluster-config`) opens the Server Config, HBA, Extensions, Tablespaces, & FDW Inspector cockpit:
- `1`, `2`, `3`, `4`, `5` switch between `Settings`, `HBA Auth`, `Extensions`, `Tablespaces`, and `FDWs`.
- `m` toggles non-default / flagged / upgradable filtering (`modified_only`).
- `Up`, `Down`, `k`, `j`, `PageUp`, `PageDown` navigate entries.
- `Enter` or `g` loads reviewed DDL (`ALTER SYSTEM`, `CREATE EXTENSION`, `ALTER EXTENSION ... UPDATE`, `CREATE TABLESPACE`, `CREATE FOREIGN DATA WRAPPER`) into the active SQL editor buffer without executing automatically.
- `r` refreshes catalog state; `Esc` closes the overlay.
The scriptable `ignatius cluster` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K _` (`data-browser`) opens the Keyset-Paginated Data Browser & Batch CRUD cockpit on the table or view that is selected in the Object Tree. Without one it opens nothing and says so:
- `j`, `k`, `Up`, `Down`, `h`, `l`, `Left`, `Right` navigate rows and columns on the current page.
- `n` / `]` advances forward and `p` / `[` steps backward. Each row is on exactly one page, under every sort, while the table does not change. A view or a table without a primary key has no next page, and the screen says so.
- `s` sorts by the selected column the first time and then toggles the direction; `r` reloads the current page.
- `Enter` / `g` loads a reviewed, primary-key-guarded `BEGIN; UPDATE ...; COMMIT;` (or `INSERT` on empty tables) into the SQL editor without executing automatically; `d` loads a primary-key-guarded `DELETE`. Keyless tables refuse batch `UPDATE`/`DELETE`. So does a table with inheritance children, because a child can hold the same key: write `UPDATE ONLY` or `DELETE FROM ONLY` yourself, or open the child.
- `Esc` closes the overlay without modifying rows or the editor.
The scriptable `ignatius browse` CLI subcommand provides non-interactive parity.

With the workbench active, `Ctrl+K /` (`plan-diff`) opens Extended `EXPLAIN (BUFFERS, WAL, SETTINGS)` & A/B Plan Diff:
- Opening on a single statement captures Plan A (Baseline); opening on a two-statement buffer captures Plan A and Plan B simultaneously and computes the A/B diff.
- `a` / `b` capture the active statement or editor buffer as Baseline (A) / Candidate (B).
- `m` toggles between estimate mode (`EXPLAIN (FORMAT JSON, VERBOSE, SETTINGS)`) and rollback-safe measured execution (`BEGIN; EXPLAIN (ANALYZE, BUFFERS, WAL, SETTINGS, FORMAT JSON); ROLLBACK;`).
- `1`, `2`, `3` switch between `Summary & Diff`, `Nodes`, and `Buffers / WAL / Settings`; `Esc` closes cleanly.
The scriptable `ignatius plan-diff` CLI subcommand provides non-interactive parity.

With Results populated, `Ctrl+K $` (`result-analytics`) opens Zero-Query Result Analytics (column distributions, null rates, `p50`/`p95`, top values, and sparklines) computed completely client-side:
- `1` / `2` switch between `Column Profiles & Sparklines` and `Top Values & Detail`.
- `j` / `k` / `Up` / `Down` step through columns; `e` opens the row export palette supporting CSV, TSV, JSON, NDJSON, Markdown, standalone Field Industrial HTML reports (`.html`), and Apache Parquet (`.parquet`).
The scriptable `ignatius analytics` CLI subcommand provides non-interactive parity.

From the command palette (or optional `[keys]` bindings `pin-result` and `compare-result`), users can pin an in-memory result baseline (`pin-result`) and compare it against a later retained result (`compare-result`) in a scrollable A/B diff overlay without touching disk. Inside the diff overlay, `f` cycles row filters (`All`, `Differences only`, `Added`, `Removed`, `Changed`), `k` cycles candidate key columns, arrow/page keys scroll vertically and horizontally, and `Esc` closes cleanly.
The offline `ignatius result-diff` CLI subcommand compares two local JSON or NDJSON exports without opening a database connection.

With the editor focused and a statement present, `Ctrl+K '` (`query-bench`) opens the Query Latency Benchmark & A/B Regression Suite overlay:
- Opening on a single statement benchmarks Baseline (A); opening on a two-statement buffer splits them into Baseline (A) and Candidate (B) for A/B comparison (default `2` warmup and `10` measured iterations).
- `1` / `2` switch between `Summary & A/B Compare` and `Latency Samples` (with per-iteration timings and a 12-bucket latency sparkline).
- `j` / `k` / `Up` / `Down` step through rows; `m` switches rollback protection (`BEGIN` / unconditional `ROLLBACK` per iteration) and runs nothing by itself (it waits while a run is in flight); with rollback off, a statement that is not a read is refused on a production connection or in a read-only session; `r` runs the benchmark; `Ctrl+C` (`cancel`) requests cancellation of a running benchmark (retryable if cancel delivery fails or the server is still running); `Esc` closes once no run is in flight (`m`, `r`, and `Esc` wait while a run is in flight, and the footer offers `Ctrl+C Cancel` and `Ctrl+Q Quit`).
The scriptable `ignatius bench` CLI subcommand provides non-interactive parity (including `--allow-write` production gating and `--fail-on-regression-pct` CI gating).

With the workbench connected, `Ctrl+K "` (`schema-snapshot`) opens the Canonical Schema Snapshot & Drift Guard overlay:
- Captures a zero-row-read `pg_catalog` snapshot across tables, columns, constraints, indexes, RLS posture/policies, views, sequences, and enums with a deterministic lowercase SHA-256 `fingerprint_sha256`.
- `1` / `2` switch between `Overview & Drift` and `Catalog Tables`.
- `j` / `k` / `Up` / `Down` navigate drift findings or catalog tables; `b` pins the current capture as the baseline; `r` captures a fresh snapshot and diffs against the baseline; `c` copies the SHA-256 fingerprint via OSC 52; `Esc` closes cleanly.
The scriptable `ignatius snapshot` CLI subcommand (`capture` and `check`) provides non-interactive parity.

With SQL in the editor, `Ctrl+K ?` (`sql-runbook`) opens the Interactive SQL Markdown Runbook overlay completely locally without opening a network connection or executing SQL:
- Splits the active editor buffer on `-- @cell <name>` markers (or statements when no markers exist) and classifies write/destructive risk via `classify_all`.
- `1` / `2` switch between `Notebook Cells` and `Safety Dry-Run Plan`.
- `j` / `k` / `Up` / `Down` select a cell; `w` toggles `allow_writes` in the dry-run safety preview; `Enter` jumps the editor caret directly to the cell's `start_line` and closes the overlay; `Esc` closes without modifying the buffer.
The scriptable `ignatius runbook` CLI subcommand provides non-interactive Markdown runbook execution, `--dry-run` planning, write guards, and Markdown/JSON/table reports.

When Results has focus, `Ctrl+K u` starts the guarded cell-to-`UPDATE` flow. The
first slice accepts only a direct single-table `SELECT` with a primary key in
the projection, and refuses a table with inheritance children, because a child
can hold the same key: write `UPDATE ONLY` yourself, or query the child. It resolves the relation in the session's search path, refuses
production-classified and server read-only sessions, asks for a literal
replacement, then shows the exact bound statement. Enter on that review sends
one parameterized update; Esc sends nothing, and the prior result is never
rerun automatically. Printable `u` remains editor input outside the chord.

Copy, generated UPDATE, production-run, analyzed-plan and parameter prompts
share a scrollable review. Up/Down and PageUp/PageDown move through its text;
Home/End and Ctrl+Home/Ctrl+End go to its beginning/end. The prompt names the
active configured keys. Acceptance stays blocked until the final page is
visible, and returning to an earlier page blocks it again. A new candidate,
next parameter or actual resize restarts that review. Typed input stays in a
fixed row. Below 40 columns by 8 rows, or without room for two body rows and
the complete command rail, enlarge the terminal or cancel. Esc and Ctrl+C
remain available. Reaching the last page establishes visibility, not that the
user read the text.

With the editor focused, `Ctrl+K q` or `Ctrl+Shift+F` formats the complete SQL
buffer locally. It changes only whitespace and layout outside strings, quoted
identifiers, dollar bodies, and comments; it is deterministic and one Undo
returns the whole previous buffer. An ambiguous or over-limit buffer stays
untouched and says what to correct. The printable `f` remains editor input.

With Results focused, `F6` refreshes a completed retained result only when its
source is exactly one read-classified statement and the connection is usable.
It sends the retained source, never the current editor buffer, so edits made
after the result do not change what is refreshed. Named parameters are prompted
again with the existing masked prompt. `Ctrl+Shift+R` is an additional direct
alias for terminals that preserve enhanced modifier reporting; traditional
terminals can encode it as `Ctrl+R`, so `F6` is the portable key shown in the
footer. The action is also in the command palette and the contextual Results
footer; it never runs on focus, filter, sorting, layout, reconnect or any other
passive transition. A failure states the actual outcome and does not retry.

When named profiles exist and no target or connection option was typed, the
first interactive frame opens the same picker. It lists a default route first,
then profiles in deterministic configuration order, with safe location, database, role, TLS,
environment, read-only and provider hints. Search is local and Enter is the
only point that starts resolution. Esc leaves the editor and connection state
unchanged. `Ctrl+K n` opens it again after a quiet session; a running query or
plan remains in control until it finishes. A session that was started with a target or
options has **Connect again as started** as its first row, which uses the same ones again.
With an open transaction the picker says that connecting rolls it back.

Choosing a profile changes the connection, not the SQL buffer. The old server
facts, result, object tree and completion snapshot are cleared while local
reading preferences remain. The runtime receives only the profile name and
resolves credentials outside the application model. Passwords, tokens and
unknown profile fields never appear in the picker.

The pane keys change only this application session. With Objects focused,
shrink/grow changes sidebar width by 2 cells within 20-60 cells, retaining at
least 30 cells for the main column. Otherwise they change editor height by
1 row, retaining at least 3 outer rows each for Editor and Results. Zoom fills
the body; Tab changes the visible zoomed pane, and repeat zoom restores the
saved shape. A split key while zoomed restores before adjusting. Resizing
clamps the visible panes without discarding the preferred shape. Compact
terminals explain that the layout is already single-pane. In short Results
panes, the grid can defer optional spacing and metadata so one row fits
beneath the column names. Paging and pointer targets follow the visible
rows. Widening or increasing the height restores details when they fit.
Active diagnostics and failed transactions keep their Results safety surface
visible: zooming another pane is refused with an explanation, and a new failure
restores the ordinary layout outside Results focus. A chord retains its current
input owner until the continuation is resolved.

An active error or failed transaction restores the split layout when focus is
outside Results, so diagnostic and recovery details stay visible. Results can
still be zoomed. Trying to zoom another pane explains how to keep those details
visible; moving focus away from Results restores the saved shape.
The pane actions keep an input overlay open, whether invoked by a chord or a
configured direct key. Other chords retain their usual input handling.

## Editing keys

The editor title keeps the caret position and unsaved status readable in the
compact workbench. An abbreviated position such as `L120 C126` gives the line
and column when the full wording needs more room.

Word movement is bound twice, with `Ctrl` and with `Alt`, because terminals do
not agree: Windows Terminal and most Linux emulators send `Ctrl` for that
gesture and macOS terminals conventionally send `Alt`. Binding both means the
key works where the user is rather than where the author was.

`Ctrl+Z` is undo rather than suspend. Raw mode turns off the terminal's own
signal handling, so the key arrives here as a key; a database client in the
middle of a statement is not something to suspend by reflex anyway.

One undo step is a word and the space after it. Character-at-a-time undo is
tedious and whole-buffer undo is frightening, and the word is the unit people
actually think in.

With the SQL editor focused, press `Ctrl+K`, release it, then press `Space` to
open completion at the cursor. `Ctrl+Space` remains a direct alias for
terminals that send it. In Warp or another terminal that reserves an Ignatius
shortcut, **Show schema completion** is also available in the command palette.
The palette entry offers local suggestions before a database is connected.
`keys.complete` sets the direct keys and `keys.begin-prefix` sets the first key
of chords. When automatic completion is enabled, editing can also open the menu.
Enter or a double-click accepts a visible selection and replaces the entire
word or quoted identifier at the caret. Click a row to select it, or scroll
the wheel over the popup to move up to three rows at a time. A one-row popup
moves one candidate per notch. After a resize or
backend change that moves the suggestions, use the updated popup before
accepting. Esc dismisses the popup and Ctrl+Z undoes an accepted replacement
in one step. If the terminal shrinks until the popup is hidden, expand it to
see and accept the selection. Tab moves focus between panes.
Use the same shortcut after a lone backslash or with the caret in the name
of a standalone psql command. The popup offers supported command names
offline. An exact name ranks first. Accepting replaces the full command name
as one edit, preserves its argument and terminator, and leaves execution to Run.
Bare relation names follow the query backend's effective schema order.
When completion asks you to qualify a relation, use its schema in the source
clause, such as `FROM public.orders`, to see that table's columns.
For duplicate columns in a join, the menu shows each available source
qualifier. Enter inserts the selected reference in one edit. A `USING`
list offers the unused names shared by the two inputs.
If the workbench shares the query connection, press `Ctrl+K r` to retry a
deferred reload once the session is idle. With Objects focused, `r` also
reloads the catalogue. The previous snapshot remains available for completion.

`Ctrl+K q` formats the complete editor buffer as one local edit. The footer
reports whether it changed, did nothing, or refused safely, and `Ctrl+Z` undoes
the complete formatting edit. `Ctrl+Shift+F` does the same where the terminal
sends it. GNOME Terminal, Xfce Terminal and Konsole open their own search instead,
and a terminal without the Kitty keyboard protocol sends it as `Ctrl+F`, which
opens Find. The hints therefore show `Ctrl+K q`.

With the editor focused, `Ctrl+/` (`toggle-comment`) toggles a `-- ` line
comment while preserving leading indentation, `Ctrl+Shift+D` (`duplicate-line`)
duplicates the current line below at the same column, and `Alt+Up` /
`Alt+Down` (`move-line-up` / `move-line-down`) swap the current line with the
adjacent line. Line moves preserve the original LF and CRLF separators.
Each edit is one undo step (`Ctrl+Z`), including `delete-line` (preserving
LF/CRLF separators and UTF-8 column clamping). `Ctrl+L` (`jump-to-line`)
opens a single-line prompt (`Jump to line`) that moves the caret to the first
non-whitespace character of the target line (clamping `1..=line_count`) without
modifying buffer text, undo history, disk state, or database state. Similarly,
`next-statement` and `prev-statement` jump across statement boundaries using the
PostgreSQL-aware statement lexer without mutating SQL text or undo history. From the
Command Palette (or a configured `[keys]` binding), `statement-outline` opens an
offline searchable outline of up to 500 non-empty SQL statements (buffers up to
1 MiB), showing `-- @name:` labels, line ranges, advisory impact badges, and a
Spotlight SQL preview, jumping the caret directly without modifying the draft
or touching the database. For single-statement edits without altering neighboring
queries, `format-statement` formats the active statement offline,
`toggle-statement-comment` toggles `-- ` comments across the active statement
(or uncomments a comment block), `wrap-statement-in-cte` wraps a `SELECT` or
`VALUES` query in `WITH base AS (...) SELECT * FROM base`,
`wrap-statement-in-count` wraps a `SELECT`, `VALUES`, or `WITH` query in `SELECT
count(*) AS row_count FROM (...) AS sub`, `wrap-statement-in-subquery` wraps a
`SELECT`, `VALUES`, `WITH`, or `TABLE` query in `SELECT * FROM (...) AS sub`,
`wrap-statement-in-temp-table` wraps it in `CREATE TEMP TABLE tmp_result AS`,
`wrap-statement-in-json-agg` wraps it in
`SELECT COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb) AS rows_json FROM (...) AS sub`,
`toggle-statement-limit` appends or removes a trailing simple `LIMIT 100` on
`SELECT`/`VALUES`/`WITH` queries (refusing `OFFSET`/`FETCH`/`FOR UPDATE`),
`toggle-statement-explain` prepends `EXPLAIN (ANALYZE, BUFFERS)` or strips
modern/legacy `EXPLAIN` prefixes, `toggle-statement-distinct` toggles `DISTINCT`
on `SELECT` queries (replacing `SELECT ALL` and refusing `DISTINCT ON (...)`),
`toggle-statement-returning` toggles trailing `RETURNING *` on `INSERT`, `UPDATE`,
`DELETE`, or `MERGE` statements (refusing custom `RETURNING` lists),
`wrap-statement-in-do-block` wraps eligible statements in a collision-safe
PL/pgSQL `DO` block, `wrap-statement-in-exists` wraps eligible queries in
`SELECT EXISTS (...) AS has_rows`, `wrap-statement-in-temp-view` wraps eligible
queries in `CREATE OR REPLACE TEMP VIEW tmp_view AS ...`,
`wrap-statement-in-materialized-cte` wraps eligible queries in
`WITH base AS MATERIALIZED (...) SELECT * FROM base`, `toggle-statement-for-update`
toggles a trailing `FOR UPDATE SKIP LOCKED` clause on eligible queries (stripping
simple `FOR UPDATE` / `NOWAIT` / `SKIP LOCKED` clauses while refusing `FOR SHARE`
or `OF ...` targets), `wrap-statement-in-not-materialized-cte` wraps eligible
queries in `WITH base AS NOT MATERIALIZED (...) SELECT * FROM base`,
`wrap-statement-in-row-number` wraps eligible queries with
`SELECT row_number() OVER () AS row_num, sub.* FROM (...) AS sub`,
`wrap-statement-in-prepare` wraps eligible query or DML statements in
`PREPARE ignatius_stmt AS`, `toggle-statement-on-conflict-do-nothing` toggles
`ON CONFLICT DO NOTHING` on `INSERT` statements (positioned cleanly before any
trailing `RETURNING` clause while refusing targeted or `DO UPDATE` clauses),
`wrap-statement-in-not-exists` wraps eligible queries in
`SELECT NOT EXISTS (...) AS is_empty`, `wrap-statement-in-json-pretty` wraps
eligible queries with
`SELECT jsonb_pretty(COALESCE(jsonb_agg(to_jsonb(sub.*)), '[]'::jsonb)) AS rows_json FROM (...) AS sub`,
`wrap-statement-in-explain-json` wraps explainable non-`EXPLAIN` queries or
DML statements in `EXPLAIN (FORMAT JSON)`, `toggle-statement-fetch-first`
toggles trailing `FETCH FIRST 100 ROWS ONLY` on eligible queries (stripping
simple trailing `FETCH FIRST|NEXT [<n>] ROW|ROWS ONLY` clauses while refusing
`LIMIT`, `OFFSET`, `FOR UPDATE/SHARE`, or `WITH TIES`),
`wrap-statement-in-explain-analyze-buffers` wraps explainable non-`EXPLAIN`
statements in `EXPLAIN (ANALYZE, BUFFERS)`, `wrap-statement-in-row-json` wraps
eligible queries in `SELECT to_jsonb(sub.*) AS row_json FROM (...) AS sub`,
`wrap-statement-in-distinct-count` wraps eligible queries in
`SELECT count(DISTINCT sub.*) AS distinct_rows, count(*) AS total_rows FROM (...) AS sub`,
`wrap-statement-in-explain-analyze-json` wraps eligible statements in `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` (preserving existing leading comments and refusing non-explainable or nested explain statements), `wrap-statement-in-result-checksum` wraps eligible read queries in `SELECT count(*) AS row_count, md5(COALESCE(string_agg(md5(sub.*::text), '' ORDER BY sub.*::text), '')) AS result_md5 FROM (<query>) AS sub`, `wrap-statement-in-declare-cursor` wraps eligible `SELECT`, `VALUES`, `WITH`, or `TABLE` queries in `BEGIN; DECLARE ignatius_cur CURSOR FOR <query>; FETCH ALL FROM ignatius_cur; CLOSE ignatius_cur; ROLLBACK;`, `toggle-statement-for-share` toggles a trailing `FOR SHARE` row lock on eligible top-level `SELECT` statements while refusing `INTO`, `UNION`/`INTERSECT`/`EXCEPT`, `DISTINCT`, `GROUP BY`, `HAVING`, `FOR UPDATE`/`NO KEY UPDATE`/`KEY SHARE`, or trailing `FETCH`, `wrap-statement-in-explain-verbose-settings` wraps eligible statements in `EXPLAIN (VERBOSE, SETTINGS, FORMAT JSON)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-duplicate-rows` wraps eligible read queries in `SELECT to_jsonb(sub.*) AS row_json, count(*) AS duplicate_count FROM (<query>) AS sub GROUP BY to_jsonb(sub.*) HAVING count(*) > 1 ORDER BY duplicate_count DESC`, `wrap-statement-in-temp-table-drop` wraps eligible read queries in `CREATE TEMP TABLE tmp_result ON COMMIT DROP AS <query>`, `toggle-statement-for-no-key-update` toggles a trailing `FOR NO KEY UPDATE` row lock on eligible `SELECT`, `TABLE`, or read-only `WITH` queries while refusing conflicting or table-targeted lock clauses, `wrap-statement-in-explain-analyze-verbose` wraps eligible statements in `EXPLAIN (ANALYZE, BUFFERS, VERBOSE, SETTINGS, FORMAT JSON)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-sample-rows` wraps eligible read queries in `SELECT * FROM (<query>) AS sub ORDER BY random() LIMIT 20`, `wrap-statement-in-distinct-rows` wraps eligible read queries in `SELECT DISTINCT * FROM (<query>) AS sub`, `toggle-statement-for-key-share` toggles a trailing `FOR KEY SHARE` row lock on eligible `SELECT`, `TABLE`, or read-only `WITH` queries while refusing conflicting or table-targeted lock clauses, `wrap-statement-in-explain-costs-off` wraps eligible statements in `EXPLAIN (COSTS OFF)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-explain-wal` wraps eligible statements in `EXPLAIN (ANALYZE, BUFFERS, WAL)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-first-row` wraps eligible read queries in `SELECT * FROM (<query>) AS sub LIMIT 1`, `toggle-statement-union-all` toggles top-level `UNION` and `UNION ALL` in eligible set queries while refusing `UNION DISTINCT`, mixed `UNION`/`UNION ALL`, or comment-split `UNION ALL`, `wrap-statement-in-explain-yaml` wraps eligible statements in `EXPLAIN (FORMAT YAML)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-explain-no-timing` wraps eligible statements in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-explain-xml` wraps eligible statements in `EXPLAIN (FORMAT XML)` (preserving leading comments and refusing DDL or nested explain statements), `toggle-statement-nowait` toggles `NOWAIT` on a trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY SHARE` row lock in eligible read queries while refusing `SKIP LOCKED` or table-targeted lock clauses, `wrap-statement-in-explain-summary` wraps eligible statements in `EXPLAIN (SUMMARY ON)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-explain-settings` wraps eligible statements in `EXPLAIN (SETTINGS ON)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-explain-verbose` wraps eligible statements in `EXPLAIN (VERBOSE)` (preserving leading comments and refusing DDL or nested explain statements), `toggle-statement-skip-locked` toggles `SKIP LOCKED` on a trailing simple `FOR UPDATE` / `FOR NO KEY UPDATE` / `FOR SHARE` / `FOR KEY SHARE` row lock in eligible read queries while refusing `NOWAIT` or table-targeted lock clauses, `wrap-statement-in-explain-buffers` wraps eligible statements in `EXPLAIN (BUFFERS)` (preserving leading comments and refusing DDL or nested explain statements), `wrap-statement-in-column-nulls` wraps eligible read queries in a `json_each(to_json(sub.*))` per-column profile in column order, counting SQL `NULL` and JSON `null` together as `null_or_json_null_count` and refusing a data-modifying `WITH`, `toggle-statement-intersect-all` toggles top-level `INTERSECT` and `INTERSECT ALL` in eligible set queries while refusing `INTERSECT DISTINCT`, mixed `INTERSECT`/`INTERSECT ALL`, or comment-split `INTERSECT ALL`, `toggle-statement-except-all` toggles top-level `EXCEPT` and `EXCEPT ALL` in eligible set queries while refusing `EXCEPT DISTINCT`, mixed `EXCEPT`/`EXCEPT ALL`, or comment-split `EXCEPT ALL`, `toggle-statement-concurrently` toggles `CONCURRENTLY` on `CREATE [UNIQUE] INDEX`, `DROP INDEX`, `REFRESH MATERIALIZED VIEW`, or `REINDEX INDEX`/`TABLE`/`SCHEMA`/`DATABASE` while refusing `REINDEX` option lists and, when adding, several index names, `CASCADE`, or `WITH NO DATA` (it cannot know that a transaction is open, which the index forms refuse with this keyword, that a table is partitioned, or that a unique index is missing; the removal notice says what the plain statement blocks), `toggle-statement-not-valid` toggles a trailing `NOT VALID` on a single `ALTER TABLE ... ADD [CONSTRAINT name] CHECK` or `FOREIGN KEY` action while refusing several actions, other constraint kinds, unterminated input, or a removal that would take a comment with it (existing rows stay unchecked until `VALIDATE CONSTRAINT`, which it does not draft), `toggle-statement-if-exists` toggles `IF EXISTS` on the listed `DROP` object kinds (it only turns a missing object into a notice and says nothing about `CASCADE`, dependencies, or privileges), `toggle-statement-if-not-exists` toggles `IF NOT EXISTS` on `CREATE TABLE`, `FOREIGN TABLE`, `INDEX`, `SEQUENCE`, `SCHEMA`, `EXTENSION`, or `MATERIALIZED VIEW` while refusing unnamed indexes (an existing object is kept as is without comparison, and `CREATE SCHEMA` with schema elements is still rejected by PostgreSQL), `toggle-statement-offset` toggles trailing `OFFSET 100` after compatible `LIMIT` clauses and strips simple `OFFSET <n> [ROW|ROWS]` while refusing `FETCH`, `FOR UPDATE/SHARE`, or non-trailing `OFFSET`, `toggle-statement-limit` toggles trailing `LIMIT 100`,
(composing cleanly after `LIMIT`, stripping simple `OFFSET <n> [ROW|ROWS]`,
and refusing `FETCH`, `FOR UPDATE/SHARE`, or non-trailing `OFFSET`),
`wrap-statement-in-transaction` wraps eligible
transactional SQL in `BEGIN; ... ROLLBACK;`, `strip-statement-comments` removes
`--` and nested `/* ... */` comments outside literals/identifiers,
`minify-statement` flattens clean SQL without line comments or multi-line tokens
onto one line, `uppercase-statement-keywords` and
`lowercase-statement-keywords` re-case only lexer-recognized SQL keywords while
preserving strings, comments, quoted identifiers, dot-qualified members, and
`::` casts, `duplicate-statement` duplicates only the active statement below a
blank line, `delete-statement` deletes only the active statement (and
redundant blank separator lines), and `copy-statement-sql` copies the active
statement through the opt-in OSC 52 confirmation review (`[clipboard] osc52 =
true`). Wraps that read a query (count, subquery, temporary table and view,
CTE, cursor and the rest of that family) refuse a data-modifying `WITH`;
`PREPARE` and `EXPLAIN` wraps accept it.

When Results has focus, `Ctrl+K g` opens the same searchable palette over the
current retained result. It lists direct result column/row jumps
(`jump-to-column`, `jump-to-row`), local sorting (`sort-result-column`),
visible-column selection, bounded width controls, type-label visibility, live
column quick-stats visibility (`toggle-column-stats`), frozen-first-column
layout (`toggle-freeze-column`), column hiding/restoration
(`hide-result-column`, `show-all-result-columns`), and reset
(`reset-result-view`).
Choosing **Choose visible columns** or **Jump to result column** opens a second
searchable palette; duplicate labels remain separate because each entry carries
its source position, and jumping to a hidden column makes it visible again.
These actions never rerun SQL.

From the Command Palette (or configurable `[keys]` bindings), operators can also
generate query-ready SQL or copy a row as JSON from the focused Results grid
without executing SQL automatically:
- `insert-where-clause` inserts `WHERE "col" = '...'` (or `WHERE "col" IS NULL`)
  for the selected cell into the active SQL editor as one undo step.
- `insert-in-list` inserts `"col" IN (...)` over distinct non-NULL visible
  values of the selected column (capped at 200 values) into the active SQL
  editor as one undo step.
- `copy-row-json` serializes the selected row as compact deterministic JSON and
  routes it through the opt-in OSC 52 confirmation review (`[clipboard] osc52 = true`
  and the 1 MiB copy limit).
- `insert-row-sql` inserts an escaped `INSERT INTO ... (...) VALUES (...);`
  statement for the selected retained row into the active SQL editor as one
  undo step (inferring a safe single-table target when available or `"table_name"`
  placeholder) without running SQL.
- A whole statement that you draft from a result, such as a row `INSERT`, `UPDATE` or
  `DELETE` or a CTE, gets lines of its own. It goes after the statement that the cursor is
  in, and that one gets the `;` that it lacks. A part of a statement, such as a `WHERE`
  clause, goes in at the cursor.
- `insert-row-sql`, `copy-table-insert-sql`, `copy-row-copy-stdin`,
  `copy-table-copy-stdin`, `insert-row-update-sql`, `insert-row-delete-sql`
  and `insert-row-upsert-sql` name the source table's columns, not result
  aliases. They refuse when a named column is an expression, constant or
  ambiguous star mix, or would be named twice. Hiding that column lets the copy
  actions and keyed `UPDATE` and upsert drafts proceed; a keyed `DELETE` names
  only its key column.
- `insert-row-update-sql` and `insert-row-delete-sql` read the primary key of the table and
  put all of it in the `WHERE`, whichever column you selected, also when you hid it. Without
  a primary key, or when the result lacks a part of it, they use the selected column, and a
  comment above the statement says that it may match several rows.
- `copy-table-upsert-sql` writes the visible rows as one `INSERT ... ON
  CONFLICT` statement keyed by the cursor column, whose uniqueness is not
  checked. It follows the source column rule above and also refuses a NULL or
  repeated key, and float text rounded by `extra_float_digits` below 1. `copy-table-typed-values-cte` writes a `VALUES` CTE whose first
  row casts to the server column types. `copy-table-create-table-sql` writes the
  result shape as `CREATE TABLE`: the source table and its column names when
  every visible column maps to it, otherwise `"table_name"` with the result
  labels. None of them has a default chord.
- `copy-row-csv`, `copy-row-tsv`, `copy-row-markdown`, `copy-row-yaml`,
  `copy-row-html`, `copy-row-toml`, `copy-row-xml`, `copy-row-sql-values`,
  `copy-row-ascii`, `copy-row-psql-expanded`, `copy-row-copy-stdin`, `copy-table-markdown`, `copy-table-csv`,
  `copy-table-json`, `copy-table-tsv`, `copy-table-ndjson`,
  `copy-table-insert-sql`, `copy-table-values-cte`, `copy-table-yaml`,
  `copy-table-columnar-json`, `copy-table-html`, `copy-table-sql-values`,
  `copy-table-toml`, `copy-table-xml`, `copy-table-ascii`,
  `copy-table-psql`, `copy-table-psql-expanded`, `copy-table-copy-stdin`, `copy-column-values`,
  `copy-column-distinct-values`, `copy-column-in-list`,
  `copy-column-json-array`, `copy-column-sql-literals`, and
  `copy-column-markdown-list` format the
  selected row (including YAML 1.2 key-value mapping, vertical HTML `<table>`
  with `<em>NULL</em>`, TOML 1.0 document, XML `<row>` element, escaped SQL
  `VALUES (...)` tuple, vertical ASCII box table, `psql \x` expanded record,
  and PostgreSQL `COPY ... FROM STDIN;` text block), visible retained table
  slice (or `WITH sample (VALUES ...)` CTE / standalone `VALUES (...), (...)`
  tuples / YAML 1.2 sequence / columnar JSON object / HTML-escaped `<table>` /
  TOML 1.0 `[[rows]]` array of tables / bounded XML `<table>` / plain ASCII
  `+---+` box table / classic `psql` aligned or `\x` expanded table /
  PostgreSQL `COPY ... FROM STDIN;` text block), visible
  non-NULL or deduplicated column values, row-ordered JSON
  array (preserving SQL `NULL` as JSON `null`), deduplicated `"col" IN (...)`
  predicate, distinct non-NULL SQL literals, or Markdown bulleted list (capped at
  `MAX_TABLE_COPY_ROWS = 200` / `DEFAULT_IN_LIST_MAX_VALUES = 200` and `1 MiB`,
  flattening embedded tabs/CR/LF to spaces in TSV and newlines in Markdown lists)
  through the same value-free
  opt-in OSC 52 confirmation review.
- `insert-row-where-clause`, `insert-row-jsonb-literal`,
  `insert-column-array-literal`, `insert-column-any-clause`,
  `insert-column-not-any-clause`, `insert-column-unnest-cte`,
  `insert-column-values-cte`, `insert-column-between-clause`,
  `insert-column-not-between-clause`,
  `insert-column-not-in-list`, `insert-cell-not-equal-clause`,
  `insert-cell-ilike-clause`, `insert-cell-not-ilike-clause`,
  `insert-cell-is-not-distinct-clause`, `insert-cell-is-distinct-clause`,
  `insert-cell-gte-clause`, `insert-cell-lte-clause`,
  `insert-cell-gt-clause`, `insert-cell-lt-clause`,
  `insert-cell-like-clause`, `insert-cell-not-like-clause`,
  `insert-cell-prefix-clause`, `insert-cell-suffix-clause`,
  `insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`,
  `insert-row-update-sql`,
  `insert-row-delete-sql`, and `insert-row-upsert-sql` draft a composite
  `WHERE "col1" = ... AND "col2" IS NULL` clause, `'{"col":...}'::jsonb`
  literal, deduplicated `ARRAY[...]` / `= ANY(ARRAY[...])` /
  `<> ALL(ARRAY[...])` / `unnest(ARRAY[...])` CTE / `VALUES (...)` CTE /
  column `[NOT] BETWEEN min AND max` / `NOT IN (...)` column
  predicate or query, negated cell `WHERE "col" <> ...` / `IS NOT NULL`,
  NULL-safe `WHERE "col" IS [NOT] DISTINCT FROM ...`, cell range bounds `WHERE "col" >= ...` / `<= ...` / `> ...` / `< ...`, or
  escaped `WHERE "col" [NOT] ILIKE ... ESCAPE '\'` / `[NOT] LIKE ... ESCAPE '\'` clause, or keyed `UPDATE` /
  `DELETE` / `ON CONFLICT` upsert statement across visible columns of the
  selected row into the active SQL editor as one undo step without executing
  SQL.
- `insert-values-cte` drafts a standalone `WITH sample ("col1", ...) AS
  (VALUES ...) SELECT * FROM sample;` CTE from up to `200` visible retained
  rows into the active SQL editor as one undo step without running SQL.
- `insert-result-column-name` and `insert-visible-column-list` paste the
  PostgreSQL-quoted identifier of the selected Results column or all currently
  visible Results columns into the active SQL editor as one undo step without
  running SQL.
- `insert-filter-where-clause`, `insert-result-order-by`, and
  `insert-cell-sql-literal` draft a PostgreSQL `WHERE` clause from the active
  Results filter, an `ORDER BY ... NULLS LAST` clause from the active column
  sort, or an escaped scalar SQL literal / `NULL` for the selected cell as one
  undo step without executing SQL, while `copy-column-stats` copies the
  selected column's `ColumnQuickStats` summary through opt-in OSC 52 review.
- `filter-by-cell` applies a local structured Results filter (`col:=value` or
  `col:null`) matching the selected retained cell without executing SQL;
  `exclude-by-cell` appends `col:!=value` / `col:!null` idempotently;
  `filter-column-null` and `filter-column-not-null` append `col:null` /
  `col:!null` on the selected column; and `clear-result-filter` clears the
  active filter while keeping the selected source row. Typing `/` in Results
  (`start-filter`) also supports column predicates (`col:val`, `col:=val`,
  `col:!=val`, `col:^prefix`, `col:$suffix`, `col:null`, `col:!null`,
  `col:empty`, `col:!empty`, numeric `col:>N`/`>=`/`<`/`<=`/`min..max`) and
  `!negation` alongside plain substring search.

From the Command Palette (or configurable `[keys]` bindings), `set-search-path`
opens a session prompt (prefilled with the selected schema in Objects or the
current `search_path`) that validates schema names and updates PostgreSQL's
session `search_path` safely via `SET search_path TO ...`.

Every session-setting control below, `set-search-path` included, needs
autocommit. It is refused while a transaction is open or failed, or before the
state has been confirmed, because PostgreSQL reverts such a change on
`ROLLBACK` or `ROLLBACK TO SAVEPOINT`. For a transaction-scoped value, type
`SET LOCAL` in the editor.

Also in `Session`, `begin-transaction`, `commit-transaction`,
`rollback-transaction`, `create-savepoint`, `rollback-to-savepoint`, and
`release-savepoint` drive PostgreSQL's transaction and savepoint lifecycle
(`BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`, `ROLLBACK TO SAVEPOINT`,
`RELEASE SAVEPOINT`) without modifying the SQL editor buffer or retained results.
`commit-transaction` requires explicit review on `[PROD]` connections, while
`rollback-transaction` and `rollback-to-savepoint` stay directly available to
recover `[TX FAILED]` sessions. `set-statement-timeout`, `set-lock-timeout`, and
`set-idle-in-tx-timeout` update live session timeouts (`0..=24h`) with `SHOW`
read-back in `Autocommit` when not busy, and `toggle-read-only` switches session
`READ ONLY` / `READ WRITE` in `Autocommit` (requiring explicit review before
disabling read-only on `[PROD]`). `set-session-isolation` updates session default
`default_transaction_isolation` and `begin-transaction-isolation` starts an explicit
`BEGIN ISOLATION LEVEL` (`Read Committed`, `Repeatable Read`, or `Serializable`)
in `Autocommit` via Command Palette pickers with `SHOW` read-back, surfacing an
`[iso: RR]` or `[iso: SER]` header badge while active and elevated.
`set-session-timezone` and `set-application-name` update or reset live session
`TimeZone` and `application_name` via parameterized `pg_catalog.set_config(...)`
/ `RESET` with `SHOW` read-back in `Autocommit` when not busy.
`set-session-role` switches or resets effective session `ROLE` (`SET ROLE` /
`RESET ROLE` with `SELECT current_user::text` read-back), `set-work-mem`
updates or resets session `work_mem` (`64kB..16GB`, normalized across `kB`/`MB`/`GB`),
and `set-session-jit`, `set-enable-seqscan`, `set-enable-indexscan`,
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
`set-jit-optimize-above-cost`, `set-min-parallel-table-scan-size`,
`set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`,
`set-geqo-effort`, `set-jit-expressions`, `set-jit-tuple-deforming`,
`set-geqo-selection-bias`, `set-geqo-seed`, `set-synchronous-commit`,
`set-bytea-output`, `set-intervalstyle`, `set-extra-float-digits`,
`set-client-min-messages`, `set-quote-all-identifiers`,
`set-check-function-bodies`, `set-row-security`,
`set-datestyle-order`, `set-parallel-maintenance-workers`,
`set-effective-io-concurrency`, `set-vacuum-cost-delay`,
`set-maintenance-work-mem`, `set-effective-cache-size`, `set-seq-page-cost`,
and `set-random-page-cost` update or reset live PostgreSQL session `jit`
(`on`/`off`), `enable_seqscan` (`on`/`off`), `enable_indexscan` (`on`/`off`),
`enable_indexonlyscan` (`on`/`off`), `enable_sort` (`on`/`off`),
`enable_hashagg` (`on`/`off`), `enable_hashjoin` (`on`/`off`),
`enable_nestloop` (`on`/`off`), `enable_bitmapscan` (`on`/`off`),
`enable_mergejoin` (`on`/`off`), `enable_material` (`on`/`off`),
`enable_memoize` (`on`/`off`), `enable_incremental_sort` (`on`/`off`),
`enable_gathermerge` (`on`/`off`), `enable_parallel_hash` (`on`/`off`),
`enable_partition_pruning` (`on`/`off`), `enable_parallel_append` (`on`/`off`),
`enable_partitionwise_join` (`on`/`off`), `enable_partitionwise_aggregate`
(`on`/`off`), `enable_tidscan` (`on`/`off`), `enable_async_append`
(`on`/`off`), `geqo` (`on`/`off`), `default_statistics_target` (`1..=10000`),
`plan_cache_mode` (`auto`/`force_generic_plan`/`force_custom_plan`),
`constraint_exclusion` (`partition`/`on`/`off`), `parallel_leader_participation`
(`on`/`off`), `hash_mem_multiplier` (`1.0..=1000.0`), `cpu_tuple_cost`
(`0.0..=100.0`), `cpu_index_tuple_cost` (`0.0..=100.0`), `cpu_operator_cost`
(`0.0..=100.0`), `parallel_setup_cost` (`0.0..=1000000.0`), `parallel_tuple_cost`
(`0.0..=100.0`), `jit_above_cost` (`-1` or `0.0..=10000000.0`),
`jit_inline_above_cost` (`-1` or `0.0..=10000000.0`),
`jit_optimize_above_cost` (`-1` or `0.0..=10000000.0`),
`jit_expressions` (`on`/`off`), `jit_tuple_deforming` (`on`/`off`),
`geqo_selection_bias` (`1.5..=2.0`), `geqo_seed` (`0.0..=1.0`),
`synchronous_commit` (`on`/`off`/`local`/`remote_write`/`remote_apply`),
`bytea_output` (`hex`/`escape`),
`IntervalStyle` (`postgres`/`postgres_verbose`/`sql_standard`/`iso_8601`),
`extra_float_digits` (`-15..=3`),
`client_min_messages` (`debug5`..`debug1`/`log`/`notice`/`warning`/`error`),
`quote_all_identifiers` (`on`/`off`), `check_function_bodies` (`on`/`off`),
`row_security` (`on`/`off`),
`DateStyle` input order (`MDY`/`DMY`/`YMD`, output stays ISO),
`max_parallel_maintenance_workers` (`0..=1024`),
`effective_io_concurrency` (`0..=1000`), `vacuum_cost_delay` (`0..=100` ms),
`max_parallel_workers_per_gather` (`0..=64`),
`join_collapse_limit` (`1..=1000`), `from_collapse_limit` (`1..=1000`),
`geqo_threshold` (`2..=1000`), `maintenance_work_mem` (`1MB..=64GB`),
`effective_cache_size` (`1MB..=1024GB`), `seq_page_cost` (`0.1..=100.0`), and
`random_page_cost` (`0.1..=100.0`) under `user_sql_gate`, surfacing conditional
`Effective role`, `work_mem`, `Maint work_mem`, `Effective cache`, `JIT`,
`Seq scan`, `Index scan`, `Index-only scan`, `Sort`, `Hash agg`, `Hash join`,
`Nested loop`, `Bitmap scan`, `Merge join`, `Materialize`, `Memoize`,
`Incremental sort`, `Gather merge`, `Parallel hash`, `Partition pruning`,
`Parallel append`, `Partitionwise join`, `Partitionwise agg`, `TID scan`,
`Async append`, `GEQO`, `Stats target`, `Plan cache mode`, `Constraint excl`,
`Parallel leader`, `Hash mem mult`, `CPU tuple cost`, `CPU idx cost`,
`CPU op cost`, `Par setup cost`, `Par tuple cost`, `JIT above cost`,
`JIT inline cost`, `JIT opt cost`,
`Min par table`, `Min par index`, `Cursor fraction`, `GEQO effort`,
`JIT exprs`, `JIT deform`, `GEQO bias`, `GEQO seed`,
`Sync commit`, `Bytea output`, `Interval style`, `Float digits`,
`Client msgs`, `Quote idents`, `Check fn bodies`, `Row security`,
`Date style`, `Par maint workers`, `IO concurrency`, `Vacuum delay`,
`Parallel workers`, `Join collapse`, `From collapse`, `GEQO threshold`,
`Seq page cost`, and `Random page cost` rows in **Connection details**.
In a terminal too short for all rows, the border of **Connection details** says
which rows are shown, and the movement keys scroll to the others.

From the Command Palette (or configurable `[keys]` bindings) while Objects is
focused, operators can also generate quoted SQL into the active editor as a
single undoable edit without executing anything against PostgreSQL:
- `object-select-preview` inserts `SELECT ... FROM "schema"."name" LIMIT 100;`
  (using loaded columns or `*`) for the selected relation and focuses Editor.
- `object-count-rows` inserts `SELECT count(*) AS row_count FROM "schema"."name";`.
- `object-insert-template` inserts `INSERT INTO "schema"."name" (...) VALUES (:...);`
  for a table/partitioned/foreign table whose columns are loaded. Only columns
  that accept explicit values get placeholders. PostgreSQL fills stored and
  virtual generated columns and `GENERATED ALWAYS` identity columns. The
  template uses `DEFAULT VALUES` when all loaded columns need PostgreSQL
  to fill them. The command palette shows the limit before staging when a
  template needs more than 64 named values. Use **Insert quoted column list**
  to draft a custom INSERT for that table. A direct binding shows the limit
  in the Objects title at compact sizes.
- `object-column-list` inserts `"col1", "col2", ...` for an object whose columns
  are loaded.
- `object-update-template` drafts a parameterized `UPDATE "schema"."name" SET
  ... WHERE ...;` for a table with loaded updatable columns, guarded by primary
  keys (`WHERE "pk" = :pk`) or an explicit `WHERE /* add condition */ false;`
  when no primary keys are loaded.
- `object-delete-template` drafts a parameterized `DELETE FROM "schema"."name"
  WHERE ...;` guarded by primary keys or `WHERE /* add condition */ false;`.
- `object-select-latest` drafts a column-sorted `SELECT * FROM "schema"."name"
  ORDER BY "column" DESC NULLS LAST LIMIT 100;` when a column row is selected.
- `object-column-distribution` drafts a grouped frequency `SELECT "column",
  COUNT(*) AS "row_count" FROM "schema"."name" GROUP BY "column" ORDER BY 2
  DESC, 1 ASC LIMIT 100;` query when a column row is selected.
- `object-column-distinct` drafts `SELECT DISTINCT "column" FROM
  "schema"."name" ORDER BY "column" ASC NULLS LAST LIMIT 100;` when a column row
  is selected.
- `object-table-size` drafts `SELECT pg_size_pretty(pg_total_relation_size(...)),
  pg_size_pretty(pg_relation_size(...)), pg_size_pretty(pg_indexes_size(...))`
  when a table, partitioned table, or materialized view (or one of its column
  rows) is selected.
- `object-table-stats` drafts a `pg_stat_user_tables` scan, tuple, vacuum, and
  analyze health query, `object-index-usage` drafts a `pg_stat_user_indexes`
  scan/size breakdown, and `object-analyze-template` drafts `ANALYZE VERBOSE
  "schema"."name";` when a table, partitioned table, or materialized view (or
  one of its column rows) is selected.
- `object-column-null-check` drafts a `count(*)` / `count("column")` /
  `null_rows` / `null_pct` coverage check when a column row is selected.
- `object-column-duplicates` drafts a `GROUP BY "column" HAVING count(*) > 1`
  duplicates query when a column row is selected, `object-table-locks` drafts a
  `pg_locks` + `pg_stat_activity` active-lock inspection query filtered by
  `::regclass`, `object-table-constraints` drafts a `pg_catalog.pg_constraint`
  definitions query for a selected table, `object-table-triggers` drafts a
  non-internal `pg_catalog.pg_trigger` query for a selected table or view,
  `object-table-policies` drafts a `pg_catalog.pg_policies` RLS policy query
  for a selected table, `object-table-grants` drafts a `pg_catalog.aclexplode`
  effective grants query for a selected relation, `object-table-io-stats`
  drafts a `pg_catalog.pg_statio_user_tables` buffer hit ratio query for a
  selected table or materialized view, `object-table-partitions` drafts a
  `pg_catalog.pg_inherits` child partitions and bounds query for a selected
  table, `object-column-stats` drafts a `pg_catalog.pg_stats` planner statistics
  query for a selected column, `object-table-foreign-keys` drafts
  outgoing/incoming `pg_constraint` foreign key inspection SQL for a selected
  table, `object-table-options` drafts `pg_class` / `pg_tablespace` storage
  options, persistence, replica identity, and RLS status SQL,
  `object-table-toast` drafts TOAST table size and page/tuple breakdown SQL,
  `object-column-minmax` drafts `min`, `max`, distinct, and non-NULL summary SQL
  for a selected column, `object-table-indexes` drafts `pg_index` index
  definitions, size, and validity SQL, `object-table-vacuum-status` drafts
  `pg_stat_user_tables` live/dead tuple and XID age SQL, `object-table-columns`
  drafts `pg_attribute` ordered column metadata, defaults, and comment SQL,
  `object-column-length-stats` drafts text character length, byte size, and
  empty-string stats SQL for a selected column, `object-table-rules` drafts
  `pg_rewrite` rewrite rule SQL, `object-table-sequences` drafts `pg_depend`
  plus `pg_sequence` owned/identity sequence SQL for a selected table,
  `object-table-dependencies` drafts dependent views/relations SQL referencing
  a selected relation, `object-column-percentiles` drafts `percentile_disc`
  (`p05`..`p99`) distribution SQL for a selected column,
  `object-table-publications` drafts `pg_publication_tables` logical
  replication publication SQL for a selected table,
  `object-table-extended-stats` drafts `pg_statistic_ext` extended planner
  statistics SQL for a selected table or materialized view,
  `object-table-index-io` drafts `pg_statio_user_indexes` per-index buffer I/O
  hit ratio SQL for a selected table or materialized view,
  `object-column-whitespace-check` drafts leading/trailing whitespace,
  control-character, and non-ASCII row count SQL for a selected column,
  `object-table-inheritance` drafts `pg_inherits` parent and child inheritance
  hierarchy SQL for a selected table, `object-table-comments` drafts
  `pg_description` table and column comment SQL for a selected relation,
  `object-table-referencing-views` drafts `pg_depend` / `pg_rewrite` views and
  materialized views referencing a selected relation,
  `object-column-case-conflicts` drafts `lower(col::text)` case-collision audit
  SQL for a selected column, `object-table-replica-identity` drafts
  `pg_class` / `pg_index` replica identity, persistence, and RLS metadata SQL for
  a selected table, `object-table-column-defaults` drafts `pg_attribute` /
  `pg_attrdef` column defaults, `NOT NULL`, identity, and generated-expression
  SQL for a selected relation, `object-table-bloat-estimate` drafts heap size,
  dead-tuple percentage, and vacuum/analyze recency SQL for a selected table or
  materialized view, `object-column-cardinality` drafts total, non-null,
  distinct, selectivity percentage, uniqueness, and duplicate-row audit SQL for
  a selected column, `object-table-autovacuum-thresholds` drafts effective
  autovacuum and autoanalyze tuple thresholds combining `reloptions` overrides
  with server GUCs for a selected table, `object-table-unused-indexes` drafts an
  unused non-primary, non-unique index audit SQL sorted by relation size for a
  selected table or materialized view, `object-table-column-grants` drafts
  explicit column-level ACL privilege grants SQL via `aclexplode(attacl)` for a
  selected relation, `object-column-pattern-profile` drafts value-shape pattern
  frequency profile SQL collapsing letters and digits for a selected column,
  `object-table-freeze-age` drafts XID and multixact freeze wraparound age SQL
  (including TOAST) for a selected table or materialized view,
  `object-table-duplicate-indexes` drafts exact and prefix-covered duplicate
  valid index audit SQL for a selected table or materialized view,
  `object-table-unindexed-fks` drafts unindexed outgoing foreign key audit SQL
  for a selected table, `object-column-empty-vs-null` drafts NULL vs empty
  string vs whitespace breakdown SQL for a selected column,
  `object-table-invalid-indexes` drafts invalid/unready/dead index audit SQL
  for a selected table or materialized view,
  `object-table-hot-updates` drafts HOT update ratio and `reloptions` audit SQL
  for a selected table,
  `object-table-column-storage` drafts column TOAST storage, compression, and
  type alignment SQL for a selected table or materialized view,
  `object-column-non-ascii` drafts non-ASCII and control-character row audit SQL
  for a selected column,
  `object-table-not-valid-constraints` drafts `NOT VALID` table constraint audit
  SQL for a selected table,
  `object-table-disabled-triggers` drafts disabled, replica, and always trigger
  audit SQL for a selected table,
  `object-table-seq-vs-idx-scans` drafts sequential vs index scan ratio SQL from
  `pg_stat_user_tables` for a selected table,
  `object-column-rare-values` drafts least-frequent column values audit SQL for
  a selected column,
  `object-table-check-constraints` drafts `CHECK` constraints audit SQL from
  `pg_catalog.pg_constraint` for a selected table,
  `object-table-dml-activity` drafts insert/update/delete write shares and
  maintenance change counters from `pg_stat_user_tables` for a selected table,
  `object-table-column-collations` drafts per-column collation provider and
  determinism metadata SQL for a selected table,
  `object-column-top-lengths` drafts longest non-null values audit SQL by
  character and octet length for a selected column,
  `object-table-exclusion-constraints` drafts `EXCLUDE` constraints audit SQL
  from `pg_catalog.pg_constraint` for a selected table,
  `object-table-generated-columns` drafts generated and identity columns audit
  SQL from `pg_catalog.pg_attribute` and `pg_catalog.pg_attrdef` for a selected
  table, `object-table-partial-indexes` drafts partial and expression indexes
  audit SQL from `pg_catalog.pg_index` for a selected table,
  `object-column-prefix-distribution` drafts 3-char prefix frequency
  distribution audit SQL for a selected column,
  `object-select-sample` drafts `TABLESAMPLE SYSTEM (1) LIMIT 100` for a
  table, partitioned table or materialized view. It samples whole pages, so rows
  are clustered and a small table often returns none,
  `object-column-indexes` drafts an audit of the indexes that use a selected
  column as a key or included column, or inside an expression or predicate
  (`key_position` and `is_key_column` are NULL for the last two). A view or
  foreign table returns no rows, and indexes created on a single partition are
  not listed under the partitioned parent,
  `object-table-visibility-map` drafts page, all-visible page and row estimates
  for a table or materialized view. The page figures are only as fresh as the
  last `VACUUM`, `ANALYZE` or DDL, not the live visibility map. It is refused for
  a partitioned table, which stores no pages of its own (pick a partition),
  `object-column-time-buckets` drafts the newest 100 days with rows and their
  counts for a `date` or `timestamp` column. It reads the whole table, days with
  no rows are absent rather than zero, day boundaries of `timestamptz` follow the
  session `TimeZone`, and domains over timestamps are refused,
  `object-vacuum-template` drafts `VACUUM (VERBOSE,
  ANALYZE) "schema"."name";` for a selected table or materialized view, and
  `object-create-index-template` drafts a
  63-byte-bounded `CREATE INDEX CONCURRENTLY` (or plain `CREATE INDEX` on
  partitioned parent tables) template when a column row under a table or
  materialized view is selected.
- `object-collapse-all` collapses all expanded branches in Objects while keeping
  root selection centered, and `clear-object-filter` clears an active `/` tree
  filter while keeping the selected node or its closest visible ancestor focused.
- `object-insert-name` inserts the quoted `"schema"."name"` at the editor caret,
  and `object-copy-name` stages an opt-in value-free OSC 52 confirmation to copy
  it.

Quick SQL and catalogue palette selections preserve the exact quoted identifier
bytes at the caret. Embedded CR and CRLF stay inside their quoted name.

With the editor focused, `Ctrl+K l` asks PostgreSQL for a structured estimated
plan for the statement under the cursor. `Ctrl+K a` opens a confirmation before
`EXPLAIN ANALYZE` executes that statement. The plan is read in the Results pane;
arrow keys move through it, Enter expands or collapses a branch, and Esc returns
to the prior ordinary result without a rerun. From the Command Palette (or
configurable `[keys]` bindings) while a plan is ready, `plan-jump-hotspot`
`plan-jump-hotspot` jumps directly to the bottleneck node,
`plan-jump-mismatch` cycles across `>= 10x` row-estimate mismatches,
`plan-jump-seq-scan` cycles across `Seq Scan` nodes, `plan-jump-nested-loop`
cycles across `Nested Loop` joins, `plan-jump-index-scan` cycles across
index/bitmap scan nodes, `plan-jump-parallel` cycles across parallel execution
nodes (`Gather`, `Gather Merge`, `Parallel ...`, or positive worker facts),
`plan-jump-sort` cycles across `Sort` / `Incremental Sort` nodes,
`plan-jump-hash` cycles across `Hash` / `Hash Join` / `HashAggregate` / batching
hash nodes, `plan-jump-buffer-read` cycles across nodes reporting positive
`Shared Read Blocks`, `Local Read Blocks`, or `Temp Read Blocks`,
`plan-jump-cte` cycles across `CTE Scan` / `WorkTable Scan` / `Subquery Scan`
and `CTE Name` / `Subplan Name` nodes, `plan-jump-bitmap-scan` cycles across
`Bitmap Heap Scan` / `Bitmap Index Scan` / `BitmapAnd` / `BitmapOr` nodes,
`plan-jump-aggregate` cycles across `Aggregate` / `GroupAggregate` /
`HashAggregate` / `WindowAgg` / `Unique` / `SetOp` nodes,
`plan-jump-merge-join` cycles across `Merge Join` nodes,
`plan-jump-materialize` cycles across `Materialize` / `Memoize` cache nodes,
`plan-jump-append` cycles across `Append` / `Merge Append` / `Recursive Union`
nodes, `plan-jump-limit` cycles across `Limit` nodes, `plan-jump-modify-table`
cycles across `ModifyTable` / `LockRows` nodes, `plan-jump-function-scan`
cycles across `Function Scan` / `Values Scan` / `Table Function Scan` /
`ProjectSet` nodes, `plan-jump-tid-scan` cycles across `Tid Scan` /
`Tid Range Scan` nodes, `plan-jump-window` cycles across `WindowAgg` nodes,
`plan-jump-multi-loop` cycles across multi-loop (`Actual Loops > 1`) nodes,
`plan-jump-subquery-scan` cycles across `Subquery Scan` nodes,
`plan-jump-setop` cycles across `SetOp` nodes, `plan-jump-lock-rows` cycles
across `LockRows` nodes, `plan-jump-values-scan` cycles across `Values Scan`
nodes, `plan-jump-unique` cycles across `Unique` nodes, `plan-jump-result`
cycles across `Result` nodes, `plan-jump-project-set` cycles across
`ProjectSet` nodes, `plan-jump-recursive-union` cycles across `Recursive Union`
nodes, `plan-jump-worktable-scan` cycles across `WorkTable Scan` nodes,
`plan-jump-sample-scan` cycles across `Sample Scan` nodes,
`plan-jump-table-function` cycles across `Table Function Scan` nodes,
`plan-jump-group` cycles across `Group` nodes,
`plan-jump-memoize` cycles across `Memoize` nodes,
`plan-jump-incremental-sort` cycles across `Incremental Sort` nodes,
`plan-jump-subplan` cycles across correlated `SubPlan` / `InitPlan` nodes,
`plan-jump-index-only-scan` cycles across `Index Only Scan` nodes,
`plan-jump-gather` cycles across `Gather` / `Gather Merge` nodes,
`plan-jump-merge-append` cycles across `Merge Append` nodes,
`plan-jump-anti-join` cycles across Anti Join (`Anti` / `Right Anti`) nodes,
`plan-jump-semi-join` cycles across Semi Join (`Semi` / `Right Semi`) nodes,
`plan-jump-outer-join` cycles across Outer Join (`Left` / `Right` / `Full`) nodes,
`plan-jump-heap-fetches` cycles across nodes reporting heap fetches,
`plan-jump-lossy-bitmap` cycles across nodes reporting lossy heap blocks,
`plan-jump-worker-shortfall` cycles across executed Gather nodes that launched
fewer workers than planned, `plan-jump-never-executed` cycles across nodes with
`Actual Loops` 0 (all four need `EXPLAIN ANALYZE`),
`plan-jump-disk-spill` cycles across disk-spilling sort/hash/temp-block nodes,
`plan-jump-filter-discard` cycles across nodes discarding rows via Filter or
Index Recheck (expanding collapsed ancestors), `plan-expand-all` /
`plan-collapse-all` toggle branch visibility locally, and `copy-plan-summary` /
`copy-plan-node` / `copy-plan-markdown` / `copy-plan-json` / `copy-plan-csv` /
`copy-plan-tsv` / `copy-plan-yaml` / `copy-plan-ndjson` / `copy-plan-mermaid` /
`copy-plan-dot` / `copy-plan-toml` / `copy-plan-xml` / `copy-plan-html` /
`copy-plan-ascii` / `copy-plan-tree`
stage the sanitized plain-text outline,
selected node detail block, GitHub-flavored Markdown plan table, structured
JSON plan report, RFC 4180 CSV table, sanitized TSV table, YAML 1.2 plan
document, NDJSON node stream, Mermaid `flowchart TD` diagram, Graphviz DOT
`digraph plan` graph, TOML 1.0 document, entity-escaped XML `<plan>` document,
HTML `<table>` document, fixed-width ASCII box table, or indented ASCII tree through the
opt-in OSC 52 confirmation review
(`[clipboard] osc52 = true`). The plan
actions are chords so `l` and `a` remain ordinary printable editor input
everywhere else.

## What a key means depends on where you are

`Enter` is the clearest case. In the editor it inserts a line break. On an object
in the tree it inserts the quoted name at the caret as one undoable edit.
On a cell in the results it opens the inspector, which
is the only thing there is to do to a value. On a schema or a group it opens them, because a
container has no name worth pasting. In the palette it confirms.

The arrow keys always navigate: right opens a node, left closes it. That
separation means `Enter` never has to guess between "use this" and "open this".
In Results, left and right move through shown source columns, so hiding a
column cannot make the selected value silently change identity.

## Modes

The pending chord, palette, completion, filters, inspector, copy confirmation,
refresh parameter prompt, cell-update value prompt and cell-update review
intercept keys before the editor sees them. They are peeled by `Esc` in the
order they were opened. A cell update has two deliberate confirmations:
entering a replacement only prepares the review, and the review is the only
point that can emit the write effect.
Help and the current error are peeled after those. The inspector is the one that
does not swallow everything: typing goes nowhere, but a key that already means
something closes it and does that thing, so `Ctrl+R` still runs. The order is fixed and tested, because a key that
does something different depending on invisible state is how an interface becomes
untrustworthy.

## Why these

**`Ctrl+C` cancels rather than quits.** In a database client the statement is the
thing you urgently need to stop, and `Ctrl+C` is the reflex for that everywhere
else. Quitting is `Ctrl+Q`, which is deliberate rather than reflexive.

**Quitting while work runs asks once.** The server goes on with a statement after
the client is gone, so the first quit names the work and the key that cancels it.
The second always leaves, whatever the server does. From the command palette, press
`Enter` on Quit a second time. `Esc` stays and does nothing else.

**Chords for execution, with a direct refresh key.** Function keys are routinely
claimed before a terminal program ever sees them: an operating system shortcut,
an assistant, a screen-recording tool. When that happens the user gets someone
else's feature instead of theirs, and there is nothing this program can do about
it from inside the terminal. Execution therefore advertises `Ctrl+R` and
`Ctrl+T`, which no platform claims by default. Refresh advertises `F6` because
traditional terminals can collapse `Ctrl+Shift+R` into `Ctrl+R`; the shifted
control form remains an extra alias where enhanced modifier reporting exists.

`F5` and `F9` remain bound for muscle memory from other database tools, and
`Ctrl+Enter` is bound for terminals that can distinguish it. Where a terminal
cannot, `Ctrl+Enter` arrives as a plain `Enter` and the binding simply never
fires, which is why plain `Enter` still inserts a line break.

**Help has two keys** for the same reason: `F1`, and `Ctrl+G` when something has
taken `F1`.

**`Esc` peels one layer at a time.** Help closes first, and the error stays,
because dismissing an error you have not read is the more expensive mistake.

**`Ctrl+K g` is contextual.** The result controls only appear when Results has
focus and a retained result exists. Their state is written in words - local
order, shown-column count, type availability, frozen-column state - so the
same workflow remains legible without colour or Unicode.

**The command palette answers a question.** It identifies itself as `Command
palette`, searches labels and intent details, groups applicable actions, and
keeps a prerequisite beside an unavailable chord. Opening, searching and
dismissing it do not execute a query or change the editor.

**No modal editing.** There is no normal mode to be trapped in. Printable keys
type. Anyone who has never used Vim can use this on the first try.

## Key release events

Terminals that speak the Kitty keyboard protocol, including Warp, can send press
and release events. Only presses are acted on. Without that, every statement
would run twice.

## Mouse verbs

Every mouse gesture resolves through the pure hit-region dispatch function and
translates to the same action the keyboard emits. Anything not listed in this
table changes nothing.

| Region | Event | Modifier | Action | Keyboard route |
| --- | --- | --- | --- | --- |
| Any pane interior | left Down | - | focus that pane | `Tab` focus cycle |
| Sidebar row | left Down | - | focus tree and select that row | arrows after focus |
| Sidebar row | left double | - | toggle expand or open, exactly as Enter on that row | `Enter` |
| Editor text cell | left Down | - | focus editor and move the caret to that position | arrows |
| Results cell | left Down | - | focus results and select that cell | arrows |
| Results cell | left double | - | open the inspector on that cell | the existing inspector toggle |
| Results header cell | left Down | - | sort cycle for that column: ascending, descending, server order | the existing grid sort controls |
| Results column edge (the header rule cell) | left Drag | - | resize that column within the grid contract's bounds | `Ctrl+K [` / `Ctrl+K ]` |
| Vertical split bar | left Drag | - | move the sidebar split within documented minimums | `Ctrl+K ,` / `Ctrl+K .` |
| Horizontal split bar | left Drag | - | move the editor/results split within documented minimums | `Ctrl+K ,` / `Ctrl+K .` |
| Overlay item | left Down | - | select that item | arrows |
| Overlay item | left double | - | accept that item, exactly as Enter | `Enter` |
| Workbench header Palette or Menu control | left Down | - | open the command palette | `Ctrl+P` or configured binding |
| Palette title Close or Keep control | left Down | - | dismiss the palette without accepting | `Esc` or configured binding |
| Save name or psql argument value | left Down | - | place the caret in the value | `Left`, `Right`, `Home`, `End` |
| Edit psql arguments Apply or Cancel | left Down | - | apply the draft edit or dismiss the prompt | displayed Apply or Cancel key |
| Palette match row | ScrollDown / ScrollUp | - | move selection up to three visible matches per notch | arrows |
| Completion candidate | left Down | - | select the visible candidate | arrows |
| Completion candidate | left double | - | insert the candidate in one undoable edit | `Enter` |
| Completion popup | ScrollDown / ScrollUp | - | move selection up to three visible candidates per notch | arrows |
| Pane under pointer | ScrollDown / ScrollUp | - | scroll that pane three rows per notch; keyboard focus does not move | `PageDown` / `PageUp`, arrows |
| Results under pointer | ScrollDown / ScrollUp | Shift | scroll visible columns | the existing column scroll keys |
| Header, footer, borders outside the regions above | any | any | nothing | not applicable |
| Anywhere | right or middle button | any | nothing (no context menus in this feature) | not applicable |
| Anywhere | Moved (no button) | any | nothing | not applicable |

Mouse capture is enabled by default (`ui.mouse = true`). Setting
`ui.mouse = false` in `config.toml` disables mouse capture entirely; every
capability remains reachable by keyboard. In terminals with mouse capture
enabled, holding `Shift` while clicking or dragging bypasses application capture
and restores terminal-native text selection. In-app copying of cell values
remains the explicit, opt-in OSC 52 route (`[clipboard] osc52 = true`).

## Configurable bindings

A `[keys]` table in `config.toml` replaces the built-in binding for an action:

```toml
[keys]
run-buffer = ["f2", "ctrl+r"]   # several keys, or one
quit = "ctrl+x"
```

Naming an action removes its defaults entirely, so what the file says is what
the keyboard does for that action. Everything else keeps its defaults.

**Three things are errors, not things to ignore**: an action name this build does
not know, a key it cannot read, and two actions on one key. The file's whole
purpose is to say what the keyboard does, so a line in it that quietly does
nothing would be worse than no file. Each is reported with what to do about it,
before the terminal is taken, and exits 3.

Keys are written case-insensitively as optional `ctrl+`, `alt+` and `shift+`
modifiers followed by one key: a single character, `f1` to `f24`, or one of
`esc`, `tab`, `enter`, `backspace`, `delete`, `insert`, `home`, `end`, `pageup`,
`pagedown`, `up`, `down`, `left`, `right`, `space`.

`shift+` alone works with a letter and with the named keys. A terminal sends
`Shift+1` as the character it types, which depends on the keyboard, so `shift+1` is
refused: bind that character instead. A letter without a capital of its own, such as
`ß`, is refused too. A bound capital letter no longer types itself.

The bindable action names are the authority in `src/ui/keymap.rs`:
`run-buffer`, `run-statement`, `refresh-result`, `cancel`, `quit`, `toggle-help`,
`focus-next`, `format-buffer`, `switch-theme`, `tune-preferences`,
`toggle-error-detail`, `dismiss`, `toggle-sidebar`, `open-palette`,
`open-result-grid`, `narrow-column`, `widen-column`,
`shrink-pane`, `grow-pane`, `zoom-pane`,
`begin-prefix`, `start-filter`, `reload-objects`, `complete`, `show-definition`,
`show-dependencies`, `save-query`, `open-query`, `prepare-psql-command`,
`edit-psql-arguments`, `remove-psql-command`, `remove-saved-query`, `export-rows`, `open-history`,
`toggle-history-recording`, `schema-diagram`, `server-activity`, `security-audit`,
`schema-diff`, `import-data`, `routine-runner`, `maintenance-ops`, `query-performance`,
`index-advisor`, `wal-observability`, `connection-pool`, `data-masking`, `data-sync`, `synthetic-seed`, `new-buffer`, `close-buffer`, `next-buffer`, `prev-buffer`, `split-buffer`, `pin-buffer`, `rename-buffer`, `snippet-library`, `restore-session`, `discard-recovery`, `lint-sql`, `logical-replication`, `cluster-config`, `stop-watch`, `data-browser`, `plan-diff`, `result-analytics`, `query-bench`, `schema-snapshot`, `sql-runbook`, `toggle-expanded-row`, `toggle-inspector`, `undo`, `redo`, `delete-forward`,
`delete-word-left`, `move-line-start`, `move-line-end`, `move-buffer-start`,
`move-buffer-end`, `find-in-buffer`, `replace-in-buffer`, `find-next`, `find-prev`,
`toggle-comment`, `duplicate-line`, `move-line-up`, `move-line-down`, `jump-to-line`, `switch-buffer`, `duplicate-buffer`, `close-other-buffers`, `next-statement`, `prev-statement`, `delete-line`, `statement-outline`,
`format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`,
`wrap-statement-in-count`, `wrap-statement-in-subquery`,
`wrap-statement-in-temp-table`, `wrap-statement-in-json-agg`,
`wrap-statement-in-do-block`, `wrap-statement-in-exists`,
`wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`,
`toggle-statement-for-update`, `wrap-statement-in-not-materialized-cte`,
`wrap-statement-in-row-number`, `wrap-statement-in-prepare`,
`toggle-statement-on-conflict-do-nothing`, `wrap-statement-in-not-exists`,
`wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`,
`toggle-statement-fetch-first`, `wrap-statement-in-explain-analyze-buffers`,
`wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`,
`wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`,
`wrap-statement-in-declare-cursor`, `toggle-statement-for-share`,
`wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`,
`wrap-statement-in-temp-table-drop`, `toggle-statement-for-no-key-update`,
`wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`,
`wrap-statement-in-distinct-rows`, `toggle-statement-for-key-share`,
`wrap-statement-in-explain-costs-off`, `wrap-statement-in-explain-wal`,
`wrap-statement-in-first-row`, `toggle-statement-union-all`,
`wrap-statement-in-explain-yaml`, `wrap-statement-in-explain-no-timing`,
`wrap-statement-in-explain-xml`, `toggle-statement-nowait`,
`wrap-statement-in-explain-summary`, `wrap-statement-in-explain-settings`,
`wrap-statement-in-explain-verbose`, `toggle-statement-skip-locked`,
`toggle-statement-offset`, `toggle-statement-limit`,
`toggle-statement-explain`, `toggle-statement-distinct`,
`toggle-statement-returning`, `wrap-statement-in-transaction`,
`strip-statement-comments`, `minify-statement`, `uppercase-statement-keywords`,
`lowercase-statement-keywords`, `duplicate-statement`, `delete-statement`,
`copy-statement-sql`,
`toggle-column-stats`, `jump-to-column`, `jump-to-row`, `sort-result-column`,
`toggle-freeze-column`, `reset-result-view`, `hide-result-column`,
`plan-jump-hotspot`, `plan-jump-mismatch`, `plan-jump-seq-scan`,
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
`plan-jump-disk-spill`, `plan-jump-filter-discard`, `plan-expand-all`,
`plan-collapse-all`, `copy-plan-summary`, `copy-plan-node`,
`copy-plan-markdown`, `copy-plan-json`, `copy-plan-csv`, `copy-plan-tsv`,
`copy-plan-yaml`, `copy-plan-ndjson`, `copy-plan-mermaid`, `copy-plan-dot`, `copy-plan-toml`,
`copy-plan-xml`, `copy-plan-html`, `copy-plan-ascii`, `copy-plan-tree`,
`show-all-result-columns`, `insert-where-clause`,
`insert-cell-not-equal-clause`, `insert-cell-ilike-clause`,
`insert-cell-not-ilike-clause`, `insert-cell-is-not-distinct-clause`,
`insert-cell-is-distinct-clause`, `insert-cell-gte-clause`, `insert-cell-lte-clause`,
`insert-cell-gt-clause`, `insert-cell-lt-clause`,
`insert-cell-like-clause`, `insert-cell-not-like-clause`,
`insert-cell-prefix-clause`, `insert-cell-suffix-clause`,
`insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`,
`insert-row-where-clause`, `insert-row-jsonb-literal`, `insert-row-update-sql`,
`insert-row-delete-sql`, `insert-row-upsert-sql`, `insert-filter-where-clause`,
`insert-result-order-by`, `insert-cell-sql-literal`, `insert-in-list`,
`insert-column-array-literal`, `insert-column-any-clause`,
`insert-column-not-any-clause`, `insert-column-unnest-cte`,
`insert-column-values-cte`, `insert-column-between-clause`,
`insert-column-not-between-clause`,
`insert-column-not-in-list`, `copy-column-in-list`,
`insert-result-column-name`, `insert-visible-column-list`,
`copy-row-json`, `insert-row-sql`, `copy-row-csv`, `copy-row-tsv`,
`copy-row-markdown`, `copy-row-yaml`, `copy-row-html`, `copy-row-toml`, `copy-row-xml`, `copy-row-sql-values`, `copy-row-ascii`, `copy-row-psql-expanded`, `copy-row-copy-stdin`, `copy-table-markdown`,
`copy-table-csv`,
`copy-table-json`, `copy-table-tsv`, `copy-table-ndjson`,
`copy-table-insert-sql`, `copy-table-values-cte`, `copy-table-yaml`,
`copy-table-columnar-json`, `copy-table-html`, `copy-table-sql-values`,
`copy-table-toml`, `copy-table-xml`, `copy-table-ascii`,
`copy-table-psql`, `copy-table-psql-expanded`, `copy-table-copy-stdin`,
`copy-table-upsert-sql`, `copy-table-typed-values-cte`,
`copy-table-create-table-sql`, `copy-column-values`,
`copy-column-distinct-values`, `copy-column-json-array`,
`copy-column-sql-literals`, `copy-column-markdown-list`, `copy-column-stats`,
`insert-values-cte`,
`set-search-path`, `set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`, `set-session-timezone`, `set-application-name`, `set-session-role`, `set-work-mem`, `set-session-jit`, `set-enable-seqscan`, `set-enable-indexscan`,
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
`set-jit-optimize-above-cost`, `set-min-parallel-table-scan-size`,
`set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`,
`set-geqo-effort`, `set-jit-expressions`, `set-jit-tuple-deforming`,
`set-geqo-selection-bias`, `set-geqo-seed`,
`set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`, `set-extra-float-digits`,
`set-client-min-messages`, `set-quote-all-identifiers`, `set-check-function-bodies`, `set-row-security`,
`set-datestyle-order`, `set-parallel-maintenance-workers`, `set-effective-io-concurrency`, `set-vacuum-cost-delay`,
`set-maintenance-work-mem`,
`set-effective-cache-size`, `set-seq-page-cost`, `set-random-page-cost`,
`toggle-read-only`,
`set-session-isolation`, `begin-transaction`, `begin-transaction-isolation`,
`commit-transaction`, `rollback-transaction`,
`create-savepoint`, `rollback-to-savepoint`, `release-savepoint`,
`filter-by-cell`, `exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, `clear-result-filter`, `object-select-preview`, `object-count-rows`,
`object-insert-template`, `object-update-template`, `object-delete-template`,
`object-column-list`, `object-select-latest`, `object-column-distribution`,
`object-column-distinct`, `object-table-size`, `object-table-stats`,
`object-index-usage`, `object-column-null-check`, `object-analyze-template`,
`object-collapse-all`, `clear-object-filter`, `object-column-duplicates`,
`object-table-locks`, `object-table-constraints`, `object-table-triggers`,
`object-table-policies`, `object-table-grants`, `object-table-io-stats`,
`object-table-partitions`, `object-column-stats`,
`object-table-foreign-keys`, `object-table-options`, `object-table-toast`,
`object-column-minmax`, `object-table-indexes`, `object-table-vacuum-status`,
`object-table-columns`, `object-column-length-stats`, `object-table-rules`,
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
`object-column-prefix-distribution`, `object-select-sample`,
`object-column-indexes`, `object-table-visibility-map`,
`object-column-time-buckets`, `object-vacuum-template`,
`object-create-index-template`,
`object-insert-name`, `object-copy-name`.

Inside the in-memory Find & Replace bar (`Ctrl+F` / `Ctrl+H`), typing and paste edit the active field, `Enter` or `F3` jumps to the next match, `Up` or `Shift+F3` jumps to the previous match, `Tab` switches between Find and Replace, `Alt+C` toggles case sensitivity (`[Aa]` vs `[aa]`), `Alt+R` replaces the active match, `Alt+A` replaces all matches as one atomic undo step, and `Esc` closes without modifying buffer SQL.

Movement keys are not bindable. They mean different things in each pane, and
rebinding them one at a time would produce an interface nobody could describe.
