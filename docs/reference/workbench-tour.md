# Workbench tour

Part of the [README](../../README.md). Screenshots and walkthroughs of the workbench.

## First-run Studio Preference Tuner

<p align="center">
  <img src="../assets/screenshots/studio-preference-tuner.png" alt="The Studio Preference Tuner review with the destination configuration file and the full UI settings patch." width="92%" />
</p>

Preview icons, theme, density, mouse support, and motion before reviewing the
settings and saving. Reopen the tuner with `ignatius setup` or choose **Tune
preferences** in the command palette.

## Fast startup and clear session posture

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/boot-reveal-still.png" />
    <img src="../assets/motion/boot-reveal.png" alt="The Ignatius startup wordmark sweeping left to right with a gleaming focus crest across connecting stages in the atelier theme, revealing 'the PostgreSQL workbench for your terminal' before opening the workbench." width="92%" />
  </picture>
</p>

On a configured launch, connecting opens with a 1.1-second wordmark reveal
across the handshake stages before handing focus to the SQL editor. A keypress
skips the reveal, and `ui.reduced-motion = true` shows the resting frame.

<p align="center">
  <img src="../assets/screenshots/workbench-overview.png" alt="The full workbench in the dark theme: top rail with role, host, database, and [PROD] marker, scrollable object tree, multi-line SQL editor with line count and focused title, and sorted result grid with coordinate readout." width="92%" />
</p>

The top rail keeps your active role, host, database, `[PROD]` / `[STAGING]` environment label, `[READ ONLY]` mode, and `[TX ACTIVE]` / `[TX FAILED]` state visible at a glance. Open **Connection and auth details** from the command palette to inspect the exact TLS mode (`require` vs `verify-full`) and cipher reported by PostgreSQL, or run `begin-transaction`, `commit-transaction`, `rollback-transaction`, named savepoint actions (`create-savepoint`, `rollback-to-savepoint`, `release-savepoint`), live session timeouts (`set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`), and autocommit read-only toggles (`toggle-read-only`), live `TimeZone` and
`application_name` updates (`set-session-timezone`, `set-application-name`),
live effective `ROLE`, `work_mem`, `maintenance_work_mem`, and `effective_cache_size` updates (`set-session-role`, `set-work-mem`, `set-maintenance-work-mem`, `set-effective-cache-size`), live planner diagnostic toggles (`set-session-jit`, `set-enable-seqscan`, `set-enable-indexscan`, `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, `set-enable-hashjoin`, `set-enable-nestloop`, `set-enable-bitmapscan`, `set-enable-mergejoin`, `set-enable-material`, `set-enable-memoize`, `set-enable-incremental-sort`, `set-enable-gathermerge`, `set-enable-parallel-hash`, `set-enable-partition-pruning`, `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, `set-parallel-workers`, `set-join-collapse-limit`, `set-from-collapse-limit`, `set-geqo-threshold`, `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, `set-default-statistics-target`, `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, `set-hash-mem-multiplier`, `set-cpu-tuple-cost`, `set-cpu-index-tuple-cost`, `set-cpu-operator-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, `set-jit-above-cost`, `set-jit-inline-above-cost`, `set-jit-optimize-above-cost`, `set-min-parallel-table-scan-size`, `set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`, `set-geqo-effort`, `set-jit-expressions`, `set-jit-tuple-deforming`, `set-geqo-selection-bias`, `set-geqo-seed`, `set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`, `set-extra-float-digits`, `set-client-min-messages`, `set-quote-all-identifiers`, `set-check-function-bodies`, `set-row-security`, `set-datestyle-order`, `set-parallel-maintenance-workers`, `set-effective-io-concurrency`, `set-vacuum-cost-delay`, `set-seq-page-cost`, `set-random-page-cost`), plus live isolation
level pickers (`set-session-isolation`, `begin-transaction-isolation`, with an
`[iso: RR]` or `[iso: SER]` header badge when elevated and backend PID/version
plus isolation status inside **Connection and auth details**) directly from the
command palette without disturbing your editor draft. Inside the editor, `statement-outline` gives you an offline searchable index of `-- @name:` and multi-statement SQL blocks with advisory impact badges and instant zero-mutation caret jumps, alongside lexer-aware statement jumps (`next-statement`, `prev-statement`), single-undo line deletion (`delete-line`), multi-tab actions (`switch-buffer`, `duplicate-buffer`, `close-other-buffers`), single-statement offline transforms (`format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, `wrap-statement-in-count`, `wrap-statement-in-subquery`, `wrap-statement-in-temp-table`, `wrap-statement-in-json-agg`, `wrap-statement-in-do-block`, `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`, `toggle-statement-for-update`, `wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`, `wrap-statement-in-prepare`, `toggle-statement-on-conflict-do-nothing`, `wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`, `toggle-statement-fetch-first`, `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, `toggle-statement-for-share`, `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, `toggle-statement-for-no-key-update`, `wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, `toggle-statement-for-key-share`, `wrap-statement-in-explain-costs-off`, `wrap-statement-in-explain-wal`, `wrap-statement-in-first-row`, `toggle-statement-union-all`, `wrap-statement-in-explain-yaml`, `wrap-statement-in-explain-no-timing`, `wrap-statement-in-explain-xml`, `toggle-statement-nowait`, `wrap-statement-in-explain-summary`, `wrap-statement-in-explain-settings`, `wrap-statement-in-explain-verbose`, `toggle-statement-skip-locked`, `wrap-statement-in-explain-buffers`, `wrap-statement-in-column-nulls`, `toggle-statement-intersect-all`, `toggle-statement-except-all`, `toggle-statement-concurrently`, `toggle-statement-not-valid`, `toggle-statement-if-exists`, `toggle-statement-if-not-exists`, `toggle-statement-offset`, `toggle-statement-limit`, `toggle-statement-explain`, `toggle-statement-distinct`, `toggle-statement-returning`, `wrap-statement-in-transaction`, `strip-statement-comments`, `minify-statement`, `uppercase-statement-keywords`, `lowercase-statement-keywords`, `duplicate-statement`, `delete-statement`), and opt-in OSC 52 `copy-statement-sql`. The editor title tracks cursor position, buffer line count (`line X, column Y · N lines`), `[modified]` state, and `[focused]` status, while the object tree and result grid add hairline scrollbars (`┃`/`│`) whenever rows overflow.

## Live query execution and grid exploration

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/run-and-settle-still.png" />
    <img src="../assets/motion/run-and-settle.png" alt="Running a query in the atelier theme: a 5-cell phosphor comet travels across the 24-cell track beside Running and the live clock, then rows land with Completed and row-gutter shimmer settling cleanly." width="92%" />
  </picture>
</p>

While a query runs, a 5-cell phosphor comet glides back and forth beside `Running` and a live tenth-of-a-second clock. When rows land, `Completed`, the header rule, and the row-number gutter flash green and settle back cleanly, alongside a right-aligned `row/total · column` coordinate readout in the toolbar. Inside the grid, `[null]`, empty strings, and literal `NULL` stay visually distinct even without colour, locally sorted columns show an inline chevron (`▾` / `▴`), searchable `jump-to-column` (with live selected-row cell previews) and 1-based `jump-to-row` prompts jump directly across retained results without rerunning SQL (`Ctrl+K g` also offers direct `sort-result-column`, `toggle-freeze-column`, `reset-result-view`, `hide-result-column`, and `show-all-result-columns` actions), a 1-line column quick-stats bar summarizes row/non-NULL/NULL/distinct counts and finite numeric `min`/`max`/`sum`/`avg` (`toggle-column-stats` or `Ctrl+K g`), and query-ready copy builders turn cells, rows, columns, active filters, local sorts, or filtered visible tables into escaped `WHERE` / `ORDER BY` / scalar literal or `NULL` / `IN (...)` / `INSERT` / composite row `WHERE` / `'...'::jsonb` literal / `WITH sample AS (VALUES ...)` / quoted column projection editor snippets (`insert-where-clause`, `insert-row-where-clause`, `insert-row-jsonb-literal`, `insert-row-update-sql`, `insert-row-delete-sql`, `insert-row-upsert-sql`, `insert-filter-where-clause`, `insert-result-order-by`, `insert-cell-sql-literal`, `insert-in-list`, `insert-column-array-literal`, `insert-column-any-clause`, `insert-column-not-any-clause`, `insert-column-unnest-cte`, `insert-column-values-cte`, `insert-column-between-clause`, `insert-column-not-between-clause`, `insert-column-not-in-list`, `insert-cell-not-equal-clause`, `insert-cell-ilike-clause`, `insert-cell-not-ilike-clause`, `insert-cell-is-not-distinct-clause`, `insert-cell-is-distinct-clause`, `insert-cell-gte-clause`, `insert-cell-lte-clause`, `insert-cell-gt-clause`, `insert-cell-lt-clause`, `insert-cell-like-clause`, `insert-cell-not-like-clause`, `insert-cell-prefix-clause`, `insert-cell-suffix-clause`, `insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`, `insert-row-sql`, `insert-values-cte`, `insert-result-column-name`, `insert-visible-column-list`) or opt-in OSC 52 row JSON, CSV, TSV, Markdown, YAML, HTML, TOML, XML, SQL VALUES, and vertical ASCII box (`copy-row-json`, `copy-row-csv`, `copy-row-tsv`, `copy-row-markdown`, `copy-row-yaml`, `copy-row-html`, `copy-row-toml`, `copy-row-xml`, `copy-row-sql-values`, `copy-row-ascii`, `copy-row-psql-expanded`, `copy-row-copy-stdin`, `copy-table-markdown`, `copy-table-csv`, `copy-table-json`, `copy-table-tsv`, `copy-table-ndjson`, `copy-table-insert-sql`, `copy-table-values-cte`, `copy-table-yaml`, `copy-table-columnar-json`, `copy-table-html`, `copy-table-sql-values`, `copy-table-toml`, `copy-table-xml`, `copy-table-ascii`, `copy-table-psql`, `copy-table-psql-expanded`, `copy-table-copy-stdin`, `copy-table-upsert-sql`, `copy-table-typed-values-cte`, `copy-table-create-table-sql`, `copy-column-values`, `copy-column-distinct-values`, `copy-column-in-list`, `copy-column-json-array`, `copy-column-sql-literals`, `copy-column-markdown-list`, `copy-column-stats`).

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/cancel-honestly-still.png" />
    <img src="../assets/motion/cancel-honestly.png" alt="Cancelling an in-flight query: the heartbeat comet turns amber and the status reads Cancellation requested until PostgreSQL returns SQLSTATE 57014." width="82%" />
  </picture>
</p>

Press `Ctrl+C` by default to cancel the current query. The workbench shows the active **Cancel** key in the footer or on a pane border at compact sizes. A query waiting for the shared connection is withdrawn before submission. For a query already on the server, the comet turns amber (`Cancellation requested`) while Ignatius waits for the outcome. PostgreSQL confirms cancellation with SQLSTATE `57014`. In-flight A/B benchmarks use the same PostgreSQL cancel request and roll back with rollback protection enabled.

## Formatting, EXPLAIN ANALYZE forensics, and A/B benchmarks

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/format-and-plan-still.png" />
    <img src="../assets/motion/format-and-plan.png" alt="Formatting a SQL buffer ripples down the editor statement gutter in green, then EXPLAIN ANALYZE opens with a KPI strip and sweeps proportional 5-cell plan micro-bars into place." width="92%" />
  </picture>
</p>

Press `Ctrl+K q` to format your SQL locally with a crisp green wave down the editor statement gutter, toggle `--` line comments (`Ctrl+/`), duplicate (`Ctrl+Shift+D` where the terminal sends it, or the command palette) or reorder (`Alt+Up`/`Alt+Down`) lines, jump to a line (`Ctrl+L`), or search and replace across the active buffer with bounded UTF-8-safe literal Find & Replace (`Ctrl+F` / `Ctrl+H`, `F3` / `Shift+F3`, atomic single-undo Replace All). Press `Ctrl+K l` for a safe estimated plan or `Ctrl+K a` for `EXPLAIN ANALYZE`: the plan explorer surfaces a KPI strip (`Nodes`, `Planning`, `Execution`, `Hotspot`), sweeps 5-cell proportional micro-bars across each node, scores exclusive self-time/self-cost so attention flags the actual bottleneck node rather than the root, and highlights `[estimate mismatch]` rows cleanly.

<p align="center">
  <img src="../assets/screenshots/plan-explorer.png" alt="The EXPLAIN ANALYZE plan explorer showing the KPI strip, proportional 5-cell self-time micro-bars, non-root exclusive-time bottleneck detection on Sort, unclipped [estimate mismatch] markers, and self time in the detail pane." width="92%" />
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="../assets/screenshots/error-diagnostics.png" alt="A server error naming a misspelled column, underlining the token and aligning a caret on a recessed SQL strip above SQLSTATE 42703 and next steps." />
      <br />
      <sub>Error carets align squarely beneath the failing SQL token.</sub>
    </td>
    <td align="center" width="50%">
      <img src="../assets/screenshots/reviewed-update.png" alt="A reviewed cell update showing the exact parameterized UPDATE statement on a recessed strip before any write leaves the client." />
      <br />
      <sub>Inline cell edits build a reviewed parameterized UPDATE first.</sub>
    </td>
  </tr>
</table>

PostgreSQL diagnostics preserve exact SQL whitespace so error carets line up under the offending token, with `Ctrl+D` toggling full SQLSTATE and severity details. Practical built-in guardrails keep mistakes cheap: inline result-cell edits preview the exact parameterized `UPDATE` and verify the observed cell value has not changed concurrently before writing (reporting 0-row conflicts without retrying), writes against `[PROD]` pause for confirmation, destructive DDL asks for the database name, `ignatius query`, `export`, `analytics`, `bench` and `plan-diff --analyze` require `--allow-write` for non-read statements on production targets, and `--read-only` enforces server-side read-only transactions.

## Spotlight command palette, chords, and floating overlays

<p align="center">
  <img src="../assets/screenshots/palette-preview.png" alt="The saved queries palette open as a floating modal with a 1-cell drop shadow over a receded workbench, featuring a Spotlight search strip, proportional scroll thumb, and syntax-highlighted SQL preview card." width="92%" />
</p>

Press `Ctrl+P` for the Spotlight command palette with fuzzy match highlighting, proportional divider scrollbars, and live SQL preview cards across commands, saved query collections (`collection/name`, `-- @tag:`, `-- @description:`), statement history, and connection profiles. Press `Ctrl+K` to open the adaptive 1/2/3-column chord guide, leaving ordinary keys free for writing SQL. Floating modals cast a crisp 1-cell architectural drop shadow over the receded workspace while keeping the header and modal-scoped footer razor sharp. Mouse gestures work out of the box and can be turned off without losing any feature.

## SQL completion

<p align="center">
  <img src="../assets/screenshots/completion-menu.png" alt="The Complete popup beside the SQL cursor, showing ranked PostgreSQL candidates and their source." width="92%" />
</p>

With the SQL editor focused, press and release `Ctrl+K`, then press `Space`
to open **Complete**. The command palette offers **Show schema completion**.
Press Enter or double-click a visible suggestion to replace the word at the
caret. A single click selects the suggestion, and the wheel moves through the
list. After a resize or a session change, accept from the updated popup.
Completion adds the schema when you select a database object at an
unqualified reference.
When joined inputs share a column name, choose the qualified source you want.
`USING` and `NATURAL JOIN` offer a merged column when its bare name is unique.
Column suggestions for bare relation names follow the query session's effective
schema order. Qualify the relation if completion asks for its schema.
When a shared connection is busy, completion can keep using the previous
catalogue. Choose **Reload the object tree** when the session is idle to refresh it.
In plain mode, repeat a deferred `\complete` after the transaction ends.

## Guided psql editing

<p align="center">
  <img src="../assets/screenshots/guided-psql-command.png" alt="The editor with a Palette control in the header, \d staged in a scratch tab, and a footer inviting the user to edit or run it." width="92%" />
</p>

To complete a psql command in the current tab, type a backslash or put the
caret in the command name, then press and release `Ctrl+K` and press `Space`.
**Complete** shows supported command names even while disconnected. Type
more letters to narrow the list. Accepting a suggestion changes only the
name and keeps existing arguments. Use Run when the draft is ready.

Click **Palette** in the workbench header (**Menu** in a narrow window), or
press `Ctrl+P`. The command palette keeps the workbench header and status in
view. Use the displayed **Choose** and **Close** keys. Search for a command
such as `\dt` or a phrase such as `list views`, `connection info` or
`repeat query`. Choose **Prepare psql command** to review the matches, or
search for **Prepare psql command** itself to browse the full list. The
picker shows the exact command, its destination and the **Stage** key when
the edit is available. Browse with the arrow keys or mouse wheel. An exact
command ranks ahead of similar commands.
Press the displayed key or double-click a row to stage it. Choose **Append to
editor SQL** to add `\watch` to a parameter-free read statement. If the
draft already contains a watch directive, Prepare offers the standalone
command in a separate tab.
Standalone `\watch` repeats the last query. Run a named-parameter query
by itself to enter values for one execution.
With the caret on a trailing `\watch`, Run Statement watches the SQL
statement immediately before it. Run Buffer watches the whole SQL prefix.
On a PROD connection, watch requires SQL the workbench classifies as a read.
Use ordinary Run for a statement that needs production review.
Use the displayed **Arguments** key (Tab by default) or click **Arguments**
when you want to supply a pattern, display setting or watch interval before
staging. **Stage** writes the command and argument in one undoable edit.
After a rejected paste, edit the value before staging or applying it.
**Cancel** returns to the same selection and filter.
Choose **Edit psql arguments** to change a pattern, display setting or watch
interval in the current draft. Type to replace the selected value, or use
the arrow keys or click in the field to edit at the caret. Clear the field to
use the command's default. A single invalid argument opens with guidance for
correction. **Apply** makes one undoable edit.
Choose **Run the whole buffer** to open staged help or change display settings
even before connecting. SQL, catalogue reads and starting a watch use a
PostgreSQL connection.
**Remove psql command** previews a directive or trailing `\watch`, including
one with a single invalid argument the argument editor can recover.
For a draft without a removable directive, the palette keeps the search
open and shows **No psql command to remove**. If a directive has repeated
`\watch` tokens on the same line, both **Edit psql arguments** and **Remove
psql command** ask you to edit the line and keep the draft in place.
Scroll to the end of a long review, then click **Remove command** or press
its displayed key.
Use the displayed **Keep** key or click **Keep** to leave the directive in
place. The edit keeps the caret with the remaining SQL, and **Undo** in the
palette restores it.
The wheel moves one match at a time when the picker shows one match. Below
40x8, resize the terminal to resume the picker.

## Live theme previews and seven adaptive palettes

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/theme-picker-still.png" />
    <img src="../assets/motion/theme-picker.gif" alt="Ctrl+P opens the command palette and typing theme: narrows it to the seven themes. Each step down the list redraws a small workbench in the next theme. Choosing paper sweeps the whole workbench from dark to light, then field-industrial and atelier are applied the same way." width="92%" />
  </picture>
</p>

Browse `Theme: ...` entries right inside the `Ctrl+P` palette to inspect a live mini-workbench preview (header, syntax-highlighted SQL, sample grid rows, and semantic swatches) before switching. Confirming a theme sweeps a crisp truecolour `ThemeCurtain` across the pane body with a luminous `Token::Focus` leading seam while switching the header and footer atomically on frame zero.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="../assets/motion/theme-curtain-still.png" />
    <img src="../assets/motion/theme-curtain.png" alt="Switching between dark, atelier, paper, and material themes behind a luminous left-to-right curtain while header and footer rails update atomically in the first frame." width="92%" />
  </picture>
</p>

Seven curated built-in palettes (`atelier`, `paper`, `material`, `field-industrial`, `dark`, `light`, and `high-contrast`) ship out of the box, or `ui.theme = "auto"` can match your terminal background via OSC 11. Every non-border foreground token across all seven palettes is pinned by automated tests at `>= 4.5:1` WCAG contrast (`>= 7.0:1` in `high-contrast`) across all four elevation surfaces.

<p align="center">
  <img src="../assets/screenshots/workbench-atelier.png" alt="The workbench in the atelier theme: object tree, a SQL editor with three open tabs, and a 14-row result sorted by amount_cents with its column statistics underneath." width="92%" />
  <br />
  <sub><code>atelier</code>: warm espresso dark, the default.</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="../assets/screenshots/workbench-paper.png" alt="The workbench in the paper theme, featuring warm archival light surfaces, multi-tab buffers, matching bracket highlighting, and an inline sort chevron." />
      <br />
      <sub><code>paper</code>: warm archival rag-paper light.</sub>
    </td>
    <td align="center" width="50%">
      <img src="../assets/screenshots/workbench-material.png" alt="The workbench in the material theme before the first query runs, showing empty-state starter keycaps." />
      <br />
      <sub><code>material</code>: cool tonal dark.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="../assets/screenshots/workbench-field-industrial.png" alt="The workbench in the field-industrial theme." />
      <br />
      <sub><code>field-industrial</code>: matte anodized slate with signal amber.</sub>
    </td>
    <td align="center" width="50%">
      <img src="../assets/screenshots/workbench-light.png" alt="The workbench in the light theme." />
      <br />
      <sub><code>light</code>: crisp daylight.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="../assets/screenshots/plan-explorer.png" alt="The query plan explorer with KPI strip, self-time micro-bars, and mismatch markers." />
      <br />
      <sub>Query plans: <code>Ctrl+K l</code> estimates safely, <code>Ctrl+K a</code> measures after confirmation.</sub>
    </td>
    <td align="center" width="50%">
      <img src="../assets/screenshots/query-bench.png" alt="The query benchmark overlay showing A/B speedup, colored latency deltas, and latency sparklines in rollback mode." />
      <br />
      <sub>A/B benchmarks, <code>Ctrl+K '</code>, isolated in <code>BEGIN</code>/<code>ROLLBACK</code> by default.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="../assets/screenshots/schema-snapshot.png" alt="The schema snapshot and drift guard overlay highlighting breaking and informational column drift." />
      <br />
      <sub>Schema snapshots and drift guard, <code>Ctrl+K &quot;</code>.</sub>
    </td>
    <td align="center" width="50%">
      <img src="../assets/screenshots/sql-runbook.png" alt="The SQL runbook dry-run planner showing blocked write cells." />
      <br />
      <sub>Interactive SQL runbooks with write-guard dry run, <code>Ctrl+K ?</code>.</sub>
    </td>
  </tr>
</table>

Every image and animation above is captured deterministically from real Ratatui
widget buffers over synthetic fixtures and framed in a 2x Retina studio window.
[Capture and render commands](../../scripts/render-showcase.py)
