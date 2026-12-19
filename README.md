<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/banner-light.svg" />
  <img src="docs/assets/banner-dark.svg" alt="Ignatius, the PostgreSQL workbench for your terminal" width="96%" />
</picture>

<p><em>A fast, full-powered PostgreSQL workbench for your terminal.</em></p>

[![CI](https://github.com/tkomane/ignatius/actions/workflows/ci.yml/badge.svg)](https://github.com/tkomane/ignatius/actions/workflows/ci.yml)
[![PostgreSQL 14-18](https://img.shields.io/badge/postgresql-14--18-25486B?labelColor=1B1917&logo=postgresql&logoColor=FAF5EC)](docs/support/compatibility.md)
[![Telemetry: none](https://img.shields.io/badge/telemetry-none-144F63?labelColor=1B1917)](docs/security/data-handling.md)
[![License](https://img.shields.io/badge/license-Apache--2.0-4B443C?labelColor=1B1917)](LICENSE)

<a href="#workbench-tour">Tour</a> &middot;
<a href="#quick-start">Quick start</a> &middot;
<a href="#everyday-keys">Keys</a> &middot;
<a href="#connecting">Connecting</a> &middot;
<a href="#scripting-and-ci">Scripting</a> &middot;
<a href="#reference">Reference</a>

<br />

<img src="docs/assets/screenshots/workbench-atelier.png" alt="The Atelier workbench with SQL editor tabs, namespace braces for schemas, numbered-list icons for sequences, and a sorted result grid distinguishing null, empty text, and literal NULL." width="96%" />

</div>

Ignatius brings full PostgreSQL IDE power straight to your terminal in one fast, local Rust binary. Write SQL across up to 16 split tabs, browse schemas with live fuzzy filtering, inspect structured JSONB and array cells, profile `EXPLAIN ANALYZE` bottlenecks, run rollback-safe A/B benchmarks, generate ER diagrams and schema diffs, monitor live server locks, and stream `COPY` imports or CI checks from the exact same engine.

No Electron bloat, no account, no cloud sync, and zero telemetry. Everything is keyboard-first with optional mouse support, works over SSH or locally, and includes clear built-in guardrails (`[PROD]` badges, `--read-only` server transactions, and reviewed confirmations) whenever you need them.

**Fast.** Instant startup, responsive async execution, and bounded transitions that yield immediately to every keystroke.<br />
**Deep.** Multi-tab SQL studio, schema-aware autocomplete, plan forensics, A/B benchmarks, ER diagrams, diffs, and live locks in one workspace.<br />
**Scriptable.** Interactive TUI and headless CLI subcommands sharing one PostgreSQL engine, configuration, and exit-code contract.

---

## Workbench tour

### First-run Studio Preference Tuner

<p align="center">
  <img src="docs/assets/screenshots/studio-preference-tuner.png" alt="The Studio Preference Tuner review with the destination configuration file and the full UI settings patch." width="92%" />
</p>

Preview icons, theme, density, mouse support, and motion before reviewing the
settings and saving. Reopen the tuner with `ignatius setup` or choose **Tune
preferences** in the command palette.

### Fast startup and clear session posture

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/boot-reveal-still.png" />
    <img src="docs/assets/motion/boot-reveal.png" alt="The Ignatius startup wordmark sweeping left to right with a gleaming focus crest across connecting stages in the atelier theme, revealing 'the PostgreSQL workbench for your terminal' before opening the workbench." width="92%" />
  </picture>
</p>

On a configured launch, connecting opens with a 1.1-second wordmark reveal
across the handshake stages before handing focus to the SQL editor. A keypress
skips the reveal, and `ui.reduced-motion = true` shows the resting frame.

<p align="center">
  <img src="docs/assets/screenshots/workbench-overview.png" alt="The full workbench in the dark theme: top rail with role, host, database, and [PROD] marker, scrollable object tree, multi-line SQL editor with line count and focused title, and sorted result grid with coordinate readout." width="92%" />
</p>

The top rail keeps your active role, host, database, `[PROD]` / `[STAGING]` environment label, `[READ ONLY]` mode, and `[TX ACTIVE]` / `[TX FAILED]` state visible at a glance. Open **Connection and auth details** from the command palette to inspect the exact TLS mode (`require` vs `verify-full`) and cipher reported by PostgreSQL, or run `begin-transaction`, `commit-transaction`, `rollback-transaction`, named savepoint actions (`create-savepoint`, `rollback-to-savepoint`, `release-savepoint`), live session timeouts (`set-statement-timeout`, `set-lock-timeout`, `set-idle-in-tx-timeout`), and autocommit read-only toggles (`toggle-read-only`), live `TimeZone` and
`application_name` updates (`set-session-timezone`, `set-application-name`),
live effective `ROLE`, `work_mem`, `maintenance_work_mem`, and `effective_cache_size` updates (`set-session-role`, `set-work-mem`, `set-maintenance-work-mem`, `set-effective-cache-size`), live planner diagnostic toggles (`set-session-jit`, `set-enable-seqscan`, `set-enable-indexscan`, `set-enable-indexonlyscan`, `set-enable-sort`, `set-enable-hashagg`, `set-enable-hashjoin`, `set-enable-nestloop`, `set-enable-bitmapscan`, `set-enable-mergejoin`, `set-enable-material`, `set-enable-memoize`, `set-enable-incremental-sort`, `set-enable-gathermerge`, `set-enable-parallel-hash`, `set-enable-partition-pruning`, `set-enable-parallel-append`, `set-enable-partitionwise-join`, `set-enable-partitionwise-aggregate`, `set-parallel-workers`, `set-join-collapse-limit`, `set-from-collapse-limit`, `set-geqo-threshold`, `set-enable-tidscan`, `set-enable-async-append`, `set-geqo`, `set-default-statistics-target`, `set-plan-cache-mode`, `set-constraint-exclusion`, `set-parallel-leader-participation`, `set-hash-mem-multiplier`, `set-cpu-tuple-cost`, `set-cpu-index-tuple-cost`, `set-cpu-operator-cost`, `set-parallel-setup-cost`, `set-parallel-tuple-cost`, `set-jit-above-cost`, `set-jit-inline-above-cost`, `set-jit-optimize-above-cost`, `set-min-parallel-table-scan-size`, `set-min-parallel-index-scan-size`, `set-cursor-tuple-fraction`, `set-geqo-effort`, `set-jit-expressions`, `set-jit-tuple-deforming`, `set-geqo-selection-bias`, `set-geqo-seed`, `set-synchronous-commit`, `set-bytea-output`, `set-intervalstyle`, `set-extra-float-digits`, `set-client-min-messages`, `set-quote-all-identifiers`, `set-check-function-bodies`, `set-row-security`, `set-datestyle-order`, `set-parallel-maintenance-workers`, `set-effective-io-concurrency`, `set-vacuum-cost-delay`, `set-seq-page-cost`, `set-random-page-cost`), plus live isolation
level pickers (`set-session-isolation`, `begin-transaction-isolation`, with an
`[iso: RR]` or `[iso: SER]` header badge when elevated and backend PID/version
plus isolation status inside **Connection and auth details**) directly from the
command palette without disturbing your editor draft. Inside the editor, `statement-outline` gives you an offline searchable index of `-- @name:` and multi-statement SQL blocks with advisory impact badges and instant zero-mutation caret jumps, alongside lexer-aware statement jumps (`next-statement`, `prev-statement`), single-undo line deletion (`delete-line`), multi-tab actions (`switch-buffer`, `duplicate-buffer`, `close-other-buffers`), single-statement offline transforms (`format-statement`, `toggle-statement-comment`, `wrap-statement-in-cte`, `wrap-statement-in-count`, `wrap-statement-in-subquery`, `wrap-statement-in-temp-table`, `wrap-statement-in-json-agg`, `wrap-statement-in-do-block`, `wrap-statement-in-exists`, `wrap-statement-in-temp-view`, `wrap-statement-in-materialized-cte`, `toggle-statement-for-update`, `wrap-statement-in-not-materialized-cte`, `wrap-statement-in-row-number`, `wrap-statement-in-prepare`, `toggle-statement-on-conflict-do-nothing`, `wrap-statement-in-not-exists`, `wrap-statement-in-json-pretty`, `wrap-statement-in-explain-json`, `toggle-statement-fetch-first`, `wrap-statement-in-explain-analyze-buffers`, `wrap-statement-in-row-json`, `wrap-statement-in-distinct-count`, `wrap-statement-in-explain-analyze-json`, `wrap-statement-in-result-checksum`, `wrap-statement-in-declare-cursor`, `toggle-statement-for-share`, `wrap-statement-in-explain-verbose-settings`, `wrap-statement-in-duplicate-rows`, `wrap-statement-in-temp-table-drop`, `toggle-statement-for-no-key-update`, `wrap-statement-in-explain-analyze-verbose`, `wrap-statement-in-sample-rows`, `wrap-statement-in-distinct-rows`, `toggle-statement-for-key-share`, `wrap-statement-in-explain-costs-off`, `wrap-statement-in-explain-wal`, `wrap-statement-in-first-row`, `toggle-statement-union-all`, `wrap-statement-in-explain-yaml`, `wrap-statement-in-explain-no-timing`, `wrap-statement-in-explain-xml`, `toggle-statement-nowait`, `wrap-statement-in-explain-summary`, `wrap-statement-in-explain-settings`, `wrap-statement-in-explain-verbose`, `toggle-statement-skip-locked`, `wrap-statement-in-explain-buffers`, `wrap-statement-in-column-nulls`, `toggle-statement-intersect-all`, `toggle-statement-except-all`, `toggle-statement-concurrently`, `toggle-statement-not-valid`, `toggle-statement-if-exists`, `toggle-statement-if-not-exists`, `toggle-statement-offset`, `toggle-statement-limit`, `toggle-statement-explain`, `toggle-statement-distinct`, `toggle-statement-returning`, `wrap-statement-in-transaction`, `strip-statement-comments`, `minify-statement`, `uppercase-statement-keywords`, `lowercase-statement-keywords`, `duplicate-statement`, `delete-statement`), and opt-in OSC 52 `copy-statement-sql`. The editor title tracks cursor position, buffer line count (`line X, column Y · N lines`), `[modified]` state, and `[focused]` status, while the object tree and result grid add hairline scrollbars (`┃`/`│`) whenever rows overflow.

### Live query execution and grid exploration

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/run-and-settle-still.png" />
    <img src="docs/assets/motion/run-and-settle.png" alt="Running a query in the atelier theme: a 5-cell phosphor comet travels across the 24-cell track beside Running and the live clock, then rows land with Completed and row-gutter shimmer settling cleanly." width="92%" />
  </picture>
</p>

While a query runs, a 5-cell phosphor comet glides back and forth beside `Running` and a live tenth-of-a-second clock. When rows land, `Completed`, the header rule, and the row-number gutter flash green and settle back cleanly, alongside a right-aligned `row/total · column` coordinate readout in the toolbar. Inside the grid, `[null]`, empty strings, and literal `NULL` stay visually distinct even without colour, locally sorted columns show an inline chevron (`▾` / `▴`), searchable `jump-to-column` (with live selected-row cell previews) and 1-based `jump-to-row` prompts jump directly across retained results without rerunning SQL (`Ctrl+K g` also offers direct `sort-result-column`, `toggle-freeze-column`, `reset-result-view`, `hide-result-column`, and `show-all-result-columns` actions), a 1-line column quick-stats bar summarizes row/non-NULL/NULL/distinct counts and finite numeric `min`/`max`/`sum`/`avg` (`toggle-column-stats` or `Ctrl+K g`), and query-ready copy builders turn cells, rows, columns, active filters, local sorts, or filtered visible tables into escaped `WHERE` / `ORDER BY` / scalar literal or `NULL` / `IN (...)` / `INSERT` / composite row `WHERE` / `'...'::jsonb` literal / `WITH sample AS (VALUES ...)` / quoted column projection editor snippets (`insert-where-clause`, `insert-row-where-clause`, `insert-row-jsonb-literal`, `insert-row-update-sql`, `insert-row-delete-sql`, `insert-row-upsert-sql`, `insert-filter-where-clause`, `insert-result-order-by`, `insert-cell-sql-literal`, `insert-in-list`, `insert-column-array-literal`, `insert-column-any-clause`, `insert-column-not-any-clause`, `insert-column-unnest-cte`, `insert-column-values-cte`, `insert-column-between-clause`, `insert-column-not-between-clause`, `insert-column-not-in-list`, `insert-cell-not-equal-clause`, `insert-cell-ilike-clause`, `insert-cell-not-ilike-clause`, `insert-cell-is-not-distinct-clause`, `insert-cell-is-distinct-clause`, `insert-cell-gte-clause`, `insert-cell-lte-clause`, `insert-cell-gt-clause`, `insert-cell-lt-clause`, `insert-cell-like-clause`, `insert-cell-not-like-clause`, `insert-cell-prefix-clause`, `insert-cell-suffix-clause`, `insert-cell-iprefix-clause`, `insert-cell-isuffix-clause`, `insert-row-sql`, `insert-values-cte`, `insert-result-column-name`, `insert-visible-column-list`) or opt-in OSC 52 row JSON, CSV, TSV, Markdown, YAML, HTML, TOML, XML, SQL VALUES, and vertical ASCII box (`copy-row-json`, `copy-row-csv`, `copy-row-tsv`, `copy-row-markdown`, `copy-row-yaml`, `copy-row-html`, `copy-row-toml`, `copy-row-xml`, `copy-row-sql-values`, `copy-row-ascii`, `copy-row-psql-expanded`, `copy-row-copy-stdin`, `copy-table-markdown`, `copy-table-csv`, `copy-table-json`, `copy-table-tsv`, `copy-table-ndjson`, `copy-table-insert-sql`, `copy-table-values-cte`, `copy-table-yaml`, `copy-table-columnar-json`, `copy-table-html`, `copy-table-sql-values`, `copy-table-toml`, `copy-table-xml`, `copy-table-ascii`, `copy-table-psql`, `copy-table-psql-expanded`, `copy-table-copy-stdin`, `copy-table-upsert-sql`, `copy-table-typed-values-cte`, `copy-table-create-table-sql`, `copy-column-values`, `copy-column-distinct-values`, `copy-column-in-list`, `copy-column-json-array`, `copy-column-sql-literals`, `copy-column-markdown-list`, `copy-column-stats`).

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/cancel-honestly-still.png" />
    <img src="docs/assets/motion/cancel-honestly.png" alt="Cancelling an in-flight query: the heartbeat comet turns amber and the status reads Cancellation requested until PostgreSQL returns SQLSTATE 57014." width="82%" />
  </picture>
</p>

Press `Ctrl+C` by default to cancel the current query. The workbench shows the active **Cancel** key in the footer or on a pane border at compact sizes. A query waiting for the shared connection is withdrawn before submission. For a query already on the server, the comet turns amber (`Cancellation requested`) while Ignatius waits for the outcome. PostgreSQL confirms cancellation with SQLSTATE `57014`. In-flight A/B benchmarks use the same PostgreSQL cancel request and roll back with rollback protection enabled.

### Formatting, EXPLAIN ANALYZE forensics, and A/B benchmarks

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/format-and-plan-still.png" />
    <img src="docs/assets/motion/format-and-plan.png" alt="Formatting a SQL buffer ripples down the editor statement gutter in green, then EXPLAIN ANALYZE opens with a KPI strip and sweeps proportional 5-cell plan micro-bars into place." width="92%" />
  </picture>
</p>

Press `Ctrl+Shift+F` to format your SQL locally with a crisp green wave down the editor statement gutter, toggle `--` line comments (`Ctrl+/`), duplicate (`Ctrl+Shift+D`) or reorder (`Alt+Up`/`Alt+Down`) lines, jump to a line (`Ctrl+L`), or search and replace across the active buffer with bounded UTF-8-safe literal Find & Replace (`Ctrl+F` / `Ctrl+H`, `F3` / `Shift+F3`, atomic single-undo Replace All). Press `Ctrl+K l` for a safe estimated plan or `Ctrl+K a` for `EXPLAIN ANALYZE`: the plan explorer surfaces a KPI strip (`Nodes`, `Planning`, `Execution`, `Hotspot`), sweeps 5-cell proportional micro-bars across each node, scores exclusive self-time/self-cost so attention flags the actual bottleneck node rather than the root, and highlights `[estimate mismatch]` rows cleanly.

<p align="center">
  <img src="docs/assets/screenshots/plan-explorer.png" alt="The EXPLAIN ANALYZE plan explorer showing the KPI strip, proportional 5-cell self-time micro-bars, non-root exclusive-time bottleneck detection on Sort, unclipped [estimate mismatch] markers, and self time in the detail pane." width="92%" />
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/error-diagnostics.png" alt="A server error naming a misspelled column, underlining the token and aligning a caret on a recessed SQL strip above SQLSTATE 42703 and next steps." />
      <br />
      <sub>Error carets align squarely beneath the failing SQL token.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/reviewed-update.png" alt="A reviewed cell update showing the exact parameterized UPDATE statement on a recessed strip before any write leaves the client." />
      <br />
      <sub>Inline cell edits build a reviewed parameterized UPDATE first.</sub>
    </td>
  </tr>
</table>

PostgreSQL diagnostics preserve exact SQL whitespace so error carets line up under the offending token, with `Ctrl+D` toggling full SQLSTATE and severity details. Practical built-in guardrails keep mistakes cheap: inline result-cell edits preview the exact parameterized `UPDATE` and verify the observed cell value has not changed concurrently before writing (reporting 0-row conflicts without retrying), writes against `[PROD]` pause for confirmation, destructive DDL asks for the database name, `ignatius query` and `ignatius bench` require `--allow-write` for non-read statements on production targets, and `--read-only` enforces server-side read-only transactions.

### Spotlight command palette, chords, and floating overlays

<p align="center">
  <img src="docs/assets/screenshots/palette-preview.png" alt="The saved queries palette open as a floating modal with a 1-cell drop shadow over a receded workbench, featuring a Spotlight search strip, proportional scroll thumb, and syntax-highlighted SQL preview card." width="92%" />
</p>

Press `Ctrl+P` for the Spotlight command palette with fuzzy match highlighting, proportional divider scrollbars, and live SQL preview cards across commands, saved query collections (`collection/name`, `-- @tag:`, `-- @description:`), statement history, and connection profiles. Press `Ctrl+K` to open the adaptive 1/2/3-column chord guide, leaving ordinary keys free for writing SQL. Floating modals cast a crisp 1-cell architectural drop shadow over the receded workspace while keeping the header and modal-scoped footer razor sharp. Mouse gestures work out of the box and can be turned off without losing any feature.

### SQL completion

<p align="center">
  <img src="docs/assets/screenshots/completion-menu.png" alt="The Complete popup beside the SQL cursor, showing ranked PostgreSQL candidates and their source." width="92%" />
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

### Guided psql editing

<p align="center">
  <img src="docs/assets/screenshots/guided-psql-command.png" alt="The editor with a Palette control in the header, \d staged in a scratch tab, and a footer inviting the user to edit or run it." width="92%" />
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

### Live theme previews and seven adaptive palettes

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/palette-themes-still.png" />
    <img src="docs/assets/motion/palette-themes.png" alt="Browsing Theme entries in the floating Spotlight palette renders live mini-workbench previews for field-industrial, material, atelier, and paper before sweeping a luminous theme curtain across the workspace." width="92%" />
  </picture>
</p>

Browse `Theme: ...` entries right inside the `Ctrl+P` palette to inspect a live mini-workbench preview (header, syntax-highlighted SQL, sample grid rows, and semantic swatches) before switching. Confirming a theme sweeps a crisp truecolour `ThemeCurtain` across the pane body with a luminous `Token::Focus` leading seam while switching the header and footer atomically on frame zero.

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/assets/motion/theme-curtain-still.png" />
    <img src="docs/assets/motion/theme-curtain.png" alt="Switching between dark, atelier, paper, and material themes behind a luminous left-to-right curtain while header and footer rails update atomically in the first frame." width="92%" />
  </picture>
</p>

Seven curated built-in palettes (`atelier`, `paper`, `material`, `field-industrial`, `dark`, `light`, and `high-contrast`) ship out of the box, or `ui.theme = "auto"` can match your terminal background via OSC 11. Every non-border foreground token across all seven palettes is pinned by automated tests at `>= 4.5:1` WCAG contrast (`>= 7.0:1` in `high-contrast`) across all four elevation surfaces.

<details>
<summary>All themes</summary>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/workbench-paper.png" alt="The workbench in the paper theme, featuring warm archival light surfaces, multi-tab buffers, matching bracket highlighting, and an inline sort chevron." />
      <br />
      <sub><code>paper</code>: warm archival rag-paper light.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/workbench-material.png" alt="The workbench in the material theme before the first query runs, showing empty-state starter keycaps." />
      <br />
      <sub><code>material</code>: cool tonal dark.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/workbench-field-industrial.png" alt="The workbench in the field-industrial theme." />
      <br />
      <sub><code>field-industrial</code>: matte anodized slate with signal amber.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/workbench-light.png" alt="The workbench in the light theme." />
      <br />
      <sub><code>light</code>: crisp daylight.</sub>
    </td>
  </tr>
</table>

</details>

<details>
<summary>More of the workbench</summary>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/plan-explorer.png" alt="The query plan explorer with KPI strip, self-time micro-bars, and mismatch markers." />
      <br />
      <sub>Query plans: <code>Ctrl+K l</code> estimates safely, <code>Ctrl+K a</code> measures after confirmation.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/query-bench.png" alt="The query benchmark overlay showing A/B speedup, colored latency deltas, and latency sparklines in rollback mode." />
      <br />
      <sub>A/B benchmarks, <code>Ctrl+K '</code>, isolated in <code>BEGIN</code>/<code>ROLLBACK</code> by default.</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/schema-snapshot.png" alt="The schema snapshot and drift guard overlay highlighting breaking and informational column drift." />
      <br />
      <sub>Schema snapshots and drift guard, <code>Ctrl+K &quot;</code>.</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/assets/screenshots/sql-runbook.png" alt="The SQL runbook dry-run planner showing blocked write cells." />
      <br />
      <sub>Interactive SQL runbooks with write-guard dry run, <code>Ctrl+K ?</code>.</sub>
    </td>
  </tr>
</table>

</details>

Every image and animation above is captured deterministically from real Ratatui
widget buffers over synthetic fixtures and framed in a 2x Retina studio window.
[Capture and render commands](scripts/render-showcase.py)

---

## Quick start

You need a Rust toolchain (rustup selects the pinned version; the minimum is 1.90.0) and Docker for the disposable practice database. Because no public release binary has been published yet, Ignatius is built from source.

```bash
git clone https://github.com/tkomane/ignatius.git
cd ignatius
cargo xtask db up      # disposable PostgreSQL 18 on ports 55432 and 55433
cargo xtask run        # open Ignatius against the practice fixture
```

On a fresh configuration, the Studio Preference Tuner previews the workbench
before you save your settings. After setup, try these in the practice database:

- Type `SELECT label, value FROM rendering_cases;` and press `Ctrl+R` to see `[null]`, empty text, and literal `NULL` side by side.
- Place your cursor on `SELECT * FROM orders WHERE customer_id = 10482;` and press `Ctrl+K l` for an estimated query plan (`Esc` closes).
- Press `Tab` into Results, pick a cell with the arrow keys, and press `Enter` to open the structured Cell Detail inspector.
- Press `Ctrl+P`, type `Theme:`, and arrow through `atelier`, `paper`, `material`, and `field-industrial` to preview them live before pressing `Enter`. Choose **Tune preferences** to reopen the full tuner.
- Press `Ctrl+K` to browse the chords, `F1` for help, and `Ctrl+Q` to quit.

When you finish, `cargo xtask db down` removes the practice containers and volumes. Synthetic fixture credentials live in `docker/dev.env` and are wired automatically by `cargo xtask run`.

To install a release build into `~/.local/bin` (or `--dir PATH`), run `cargo xtask install`, then check and connect to any PostgreSQL instance using `.pgpass`, `PGPASSWORD`, or the masked prompt:

```bash
ignatius connect --check "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"
ignatius connect "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"
```

`--check` verifies reachability, authentication, and TLS stage without launching the full-screen TUI.

Ignatius is built and tested across macOS, Linux, and Windows in CI. Warp on macOS and Windows Terminal on Windows 11 are first-class targets; human interactive acceptance and ADR-0008 owner signing gates remain open and are tracked in [the compatibility guide](docs/support/compatibility.md). The full three-pane workspace fits 80x24 and adapts cleanly down to 40x8.

---

## Everyday keys

| Key | What it does |
| --- | --- |
| `Ctrl+R` | Run the whole buffer (`F5` also works) |
| `Ctrl+T` | Run the statement at the cursor (`F9` also works) |
| `Ctrl+C` | Cancel the running statement or benchmark |
| `Tab` | Move focus between the object tree, editor, and results |
| `Ctrl+P` | Open the command palette |
| `Ctrl+K` | Start a two-key chord and display every follow-up key |
| `Ctrl+K`, then `Space` | Show schema completion (`Ctrl+Space` also works when forwarded by the terminal) |
| `Ctrl+Shift+F` | Format the SQL buffer locally |
| `F1` | Show or hide help (`Ctrl+G` where `F1` is unavailable) |
| `Ctrl+Q` | Quit |

Every action has a configurable name under `[keys]`, every chord appears in help, and the complete reference lives below in [the chord menu](#two-key-chord-menu-ctrlk) and [the keymap](docs/design/keymap.md).

In SQL files with CRLF endings, End stops before the line break. Left,
Right, Delete and Backspace treat it as one unit. Enter and Duplicate line
use the local line ending.

For SQL completion in Warp or another terminal that uses `Ctrl+Space`, press
`Ctrl+K`, release it, then press plain `Space` while the editor has focus. You
can also open the command palette and choose **Show schema completion**.

---

## Connecting

### URIs and Flags

```bash
# A connection URI. Keep the password out of it.
ignatius connect "postgres://app_user@db.internal:5432/analytics?sslmode=verify-full"

# Multi-host failover with bounded statement, lock, and idle-in-transaction timeouts and search_path
ignatius connect --host primary.internal,standby.internal --port 5432 --username app_user --dbname analytics --target-session-attrs read-write --statement-timeout 30s --lock-timeout 500ms --idle-in-transaction-session-timeout 60s --search-path analytics,public

# Individual flags, asking PostgreSQL to enforce a read-only primary or standby session
ignatius connect --host db.internal --port 5432 --username app_user --dbname analytics --sslmode verify-full --read-only --target-session-attrs read-only

# A named profile
ignatius connect @production-orders
```

Multi-host lists (`host1,host2`, up to 16 endpoints) fail over sequentially alongside `target_session_attrs` (`any`, `read-write`, `read-only`, `primary`, `standby`), defaulting to `verify-full` whenever any candidate host is non-local, re-consulting `.pgpass` per endpoint, never downgrading TLS, and never retrying once a session succeeds. `--statement-timeout`, `--lock-timeout`, and `--idle-in-transaction-session-timeout` (or profile timeout settings up to 24h) enforce session timeouts at startup alongside `--search-path` (`SET search_path TO ...` using `quote_identifier`), while unsupported options such as `sslcrl` or `channel_binding` fail explicitly rather than being silently ignored.

### Configuration Profiles (`config.toml`)

Configuration lives in `~/.config/ignatius/config.toml` on Linux and macOS, or `%APPDATA%\ignatius\config.toml` on Windows. Profiles never store passwords.
When a full-screen session starts without a configuration file or a pending
crash recovery, the Studio Preference Tuner previews icons, theme, density,
mouse support, and motion. Review the destination and settings before saving.
Reopen it with `ignatius setup` or **Tune preferences** in the command palette
(`Ctrl+P` by default).

Press `Esc` during the first run to choose the built-in defaults and see
whether they were saved. On later visits, `Esc` cancels the preview.
Use `--no-setup` or `IGNATIUS_NO_SETUP=1` to bypass first-run setup without
creating a configuration file. Run `ignatius setup --install-font` to install
the bundled symbols font offline, then select `nerd-font` in the tuner to use
it. [First-run preferences and offline fonts](docs/support/compatibility.md#first-run-preferences-and-offline-fonts)

```toml
schema_version = 1

[ui]
theme = "auto"              # "dark", "light", "high-contrast", "field-industrial", "material", "atelier", "paper", "custom", or "auto" (OSC 11)
mouse = true                # enable mouse clicks, drags, and scrolling
density = "comfortable"     # "comfortable" or "compact"
reduced-motion = false      # set true to disable animations
glyphs = "nerd-font"        # "unicode", "ascii", or "nerd-font"

[profiles.local-dev]
host = "127.0.0.1"
port = 55432
dbname = "ignatius_demo"
user = "ignatius_test"
sslmode = "disable"
environment = "dev"

[profiles.staging-analytics]
host = "staging-db.internal"
port = 5432
dbname = "analytics"
user = "analyst"
sslmode = "require"
environment = "staging"

[profiles.production-orders]
host = "orders-primary.internal"
port = 5432
dbname = "orders"
user = "readonly_admin"
sslmode = "verify-full"
environment = "prod"        # triggers [PROD] header badge and write guards
read-only = true            # enforces PostgreSQL session read-only transaction mode
```

With profiles configured and no target argument passed, Ignatius opens a searchable connection picker; `Ctrl+K n` brings it back at any time. `nerd-font` icons are strictly opt-in and never guessed from terminal environment variables.

### Cloud Identity

Profiles can request short-lived tokens from your cloud CLI over TLS:

- `auth = "entra"` runs `az account get-access-token --resource-type oss-rdbms`
- `auth = "aws"` runs `aws rds generate-db-auth-token`
- `auth = "gcp"` runs `gcloud sql generate-login-token`

Token negotiation is tested end-to-end against PostgreSQL over verified TLS; live cloud-hosted provider runs await controlled accounts as recorded in [the compatibility guide](docs/support/compatibility.md#cloud-identity-providers).

### Where Passwords Come From

Resolution order: connection string, `PGPASSWORD`, `.pgpass`, then a masked prompt. Any `.pgpass` readable by group or others is refused with the exact `chmod` fix. Secrets stay in memory only while authenticating, never land in config or history, and pass through a single redaction path before anything reaches display or logs.

---

## Local-first privacy

- **Zero third-party network calls.** No telemetry, no update pings, no accounts, and no sync. Ignatius connects only to the PostgreSQL servers you specify.
- **Result rows stay ephemeral** unless you explicitly export them.
- **History logs only SQL text, never result data**, and omits statements containing password-like tokens. Pause recording anytime with `Ctrl+K v`, skip a session with `--no-history`, or disable it with `history.enabled = false`.
- **Unsaved buffers survive crashes** in a bounded recovery journal (disabled when `--no-history` or `history.enabled = false` is set; pausing with `Ctrl+K v` leaves recovery active). Inspect, export, or discard journals from the CLI:

```bash
ignatius recovery status
ignatius recovery restore --format sql > recovered.sql
ignatius recovery discard
```

In the workbench, `Ctrl+K r` restores the active draft and omits empty scratch
tabs. If the active scratch tab was omitted, recovery selects the next retained
tab or falls back to the last retained tab. Clearing a file-backed tab is a
recoverable edit. `ignatius recovery restore --format json` preserves its
exact text and file association. If you clear a file-backed draft while a
recovery decision is pending, the restored workspace keeps the draft beside
the recovered tabs. If they exceed 16 tabs together, both the current
workspace and the journal stay available.

Each data directory has one recovery slot. The first workbench to claim it
keeps it until exit. Another workbench using that directory stays editable
and warns you to save its drafts. Set a different `IGNATIUS_DATA_DIR` when
opening a workbench that needs its own recovery. The CLI can inspect and export
the latest checkpoint. Close the workbench using the slot before running
`ignatius recovery discard`.

If recovery retained only the beginning of a draft, the capsule, recovery
status and SQL export identify the missing tail. The warning stays with
the recovered draft through later edits and checkpoints.

On Unix, an external `SIGTERM` closes the workbench and keeps interrupted
drafts available for recovery. Deliberate Quit records a clean exit after any
earlier recovery decision has been resolved.

Paths, file permissions, and retention lifetimes are documented in [data handling](docs/security/data-handling.md).

---

## Scripting and CI

The same binary runs headlessly without a terminal UI. `ignatius query` reads SQL from `-c`, `-f`, or stdin and writes `table`, `csv`, `tsv`, `json`, `ndjson`, `markdown`, or `insert`:

```bash
ignatius query "$DATABASE_URL" -c "SELECT order_id, total FROM orders" --format json

# Named parameters come from environment variables, never CLI arguments
IGNATIUS_MONTH=2026-11 ignatius query "$DATABASE_URL" -f monthly.sql --param-env month=IGNATIUS_MONTH

# Stream large exports safely; interrupted writes leave a .partial file and exit 9
ignatius query "$DATABASE_URL" -c "SELECT * FROM audit_log" --format csv --output audit.csv
```

Against a production-classified target, `ignatius query` and `ignatius bench` refuse any non-read statement unless `--allow-write` is passed.

### Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | A check found a policy threshold violation (`lint --fail-on`, `snapshot check --fail-on`, `growth --fail-on`, `bench`, or `fleet` drift) |
| `2` | Usage error or guard refusal |
| `3` | Configuration error |
| `4` | Could not reach the server |
| `5` | Reached the server; credentials rejected |
| `6` | TLS failed under the requested policy |
| `7` | PostgreSQL reported an error for a statement |
| `8` | Cancelled |
| `9` | Export interrupted; a `.partial` file may remain |
| `70` | Internal error |

<details>
<summary>Every command, with an example</summary>

Descriptions match each command's `--help`.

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
ignatius diff "$DATABASE_URL" --source-schema public --target-schema reporting

# Server activity and locks, roles and RLS, routines, LISTEN and NOTIFY, maintenance
ignatius activity "$DATABASE_URL" --locks
ignatius audit "$DATABASE_URL" --section rls --schema public
ignatius run-routine "$DATABASE_URL" process_order -a 42 --rollback true
ignatius profile-routine "$DATABASE_URL" calculate_tax --format json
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

</details>

---

## Reference

### Two-Key Chord Menu (`Ctrl+K`)

Press `Ctrl+K` to open the live chord guide showing every key that can follow; press one to act, or `Esc` to step back. Chords keep ordinary letters free for writing SQL.
`Ctrl+Q` quits even while the chord guide is open.
Shrinking below 40 columns or 8 rows dismisses the guide and shows how to
resize or use `ignatius query`. Enlarge the terminal to open a new chord.

<details>
<summary>Every chord</summary>

| After `Ctrl+K` | Description |
| --- | --- |
| `Space` | Show schema completion |
| `,` | Shrink the sidebar or editor share |
| `.` | Grow the sidebar or editor share |
| `z` | Zoom the focused pane or restore the layout |
| `b` | Show or hide the object tree |
| `p` | Open the command palette |
| `c` | Copy the selected result value |
| `u` | Generate a reviewed UPDATE from the selected cell |
| `q` | Format the SQL buffer |
| `n` | Choose a connection |
| `g` | Open result grid controls |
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
| `v` | Pause or resume recording statements |
| `d` | Show the selected object's definition |
| `y` | Show what depends on the selected object |
| `w` | Save the buffer as a named query |
| `o` | Open a saved query |
| `e` | Write the rows on screen to a file |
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

</details>

When an unsaved crash-recovery journal is waiting at startup, `Ctrl+K r` restores the buffers and `Ctrl+K d` discards the journal.

### Mouse

Mouse capture is enabled by default. Click to focus a pane or select a cell, double-click to expand or inspect, click a column header to cycle its local sort, drag a column divider or pane split to resize, and scroll with the wheel (`Shift` scrolls results horizontally). Hold `Shift` while dragging to let your terminal select text directly. Set `ui.mouse = false` to hand every gesture back to the terminal without losing any capability.

### Capabilities

<details>
<summary>What the workbench and command line can do</summary>

Feature slugs such as `026-schema-er-diagrams` correspond to [the roadmap](docs/product/roadmap.md).

**Exploring and querying**

- Object tree across schemas, tables, views, functions, indexes, constraints, and sequences, with fuzzy filter highlighting, hairline scrollbars, definitions (`Ctrl+K d`), reverse dependencies (`Ctrl+K y`), live `search_path` switching (`set-search-path`), and safe non-executing quick SQL builders (`object-select-preview`, `object-count-rows`, `object-insert-template`, `object-update-template`, `object-delete-template`, `object-column-list`, `object-select-latest`, `object-column-distribution`, `object-column-distinct`, `object-table-size`, `object-table-stats`, `object-index-usage`, `object-column-null-check`, `object-analyze-template`, `object-column-duplicates`, `object-table-locks`, `object-table-constraints`, `object-table-triggers`, `object-table-policies`, `object-table-grants`, `object-table-io-stats`, `object-table-partitions`, `object-column-stats`, `object-table-foreign-keys`, `object-table-options`, `object-table-toast`, `object-column-minmax`, `object-table-indexes`, `object-table-vacuum-status`, `object-table-columns`, `object-column-length-stats`, `object-table-rules`, `object-table-sequences`, `object-table-dependencies`, `object-column-percentiles`, `object-table-publications`, `object-table-extended-stats`, `object-table-index-io`, `object-column-whitespace-check`, `object-table-inheritance`, `object-table-comments`, `object-table-referencing-views`, `object-column-case-conflicts`, `object-table-replica-identity`, `object-table-column-defaults`, `object-table-bloat-estimate`, `object-column-cardinality`, `object-table-autovacuum-thresholds`, `object-table-unused-indexes`, `object-table-column-grants`, `object-column-pattern-profile`, `object-table-freeze-age`, `object-table-duplicate-indexes`, `object-table-unindexed-fks`, `object-column-empty-vs-null`, `object-table-invalid-indexes`, `object-table-hot-updates`, `object-table-column-storage`, `object-column-non-ascii`, `object-table-not-valid-constraints`, `object-table-disabled-triggers`, `object-table-seq-vs-idx-scans`, `object-column-rare-values`, `object-table-check-constraints`, `object-table-dml-activity`, `object-table-column-collations`, `object-column-top-lengths`, `object-table-exclusion-constraints`, `object-table-generated-columns`, `object-table-partial-indexes`, `object-column-prefix-distribution`, `object-select-sample`, `object-column-indexes`, `object-table-visibility-map`, `object-column-time-buckets`, `object-vacuum-template`, `object-create-index-template`, `object-insert-name`), tree navigation helpers (`object-collapse-all`, `clear-object-filter`), plus opt-in OSC 52 qualified-name copying (`object-copy-name`). The path editor preserves transaction isolation setup before the first query.
- Quick SQL and catalogue palette selections preserve the exact quoted names at the editor caret, including embedded carriage returns. One Undo restores the draft.
- The Objects **Insert template** prompts for columns that accept explicit values. PostgreSQL fills generated columns and `GENERATED ALWAYS` identity columns. A table with only those columns gets a `DEFAULT VALUES` template.
- **Insert template** stages up to 64 named values. When the table needs more values, **Insert quoted column list** gives you the names for a custom INSERT.
- Up to 16 SQL editor buffers with tab pills, searchable buffer switching (`switch-buffer`), scratch duplication (`duplicate-buffer`), pinned-safe tab cleanup (`close-other-buffers`), session tab pinning (`Ctrl+K 9`) and renaming (`Ctrl+K 0`), vertical/horizontal split views (`Ctrl+K =`, `Ctrl+K \`), SQL-aware delimiter matching, local formatting with statement gutter ripples, line ops (`Ctrl+/` comment, `Ctrl+Shift+D` duplicate, `Alt+Up`/`Alt+Down` move, `delete-line`, `Ctrl+L` jump to line, `next-statement`/`prev-statement`), bounded UTF-8-safe literal Find & Replace (`Ctrl+F` / `Ctrl+H`, `F3` / `Shift+F3`), snippet library (`Ctrl+K ;`), saved query collections with `-- @tag:` / `-- @description:` headers (`Ctrl+K w`, `Ctrl+K o`, `ignatius queries`), History Spotlight preview with `@db:`/`@env:`/`@status:` filters (`Ctrl+K s`, `ignatius history search|stats|export`), and bounded bracketed paste.
- Moving SQL lines up or down preserves the script's LF and CRLF separators. One Undo restores the original text and caret.
- The compact editor title keeps the caret position and shows `unsaved` when the full `[modified]` badge cannot fit.
- Result grid with inline sort chevrons, toolbar coordinate readout (`row/total · column`), hairline scrollbars, direct `jump-to-column` / `jump-to-row` navigation and bindable `sort-result-column` / `toggle-freeze-column` / `reset-result-view` / `hide-result-column` / `show-all-result-columns` controls, live column quick-stats (`toggle-column-stats`), query-ready SQL/JSON builders (`insert-where-clause`, `insert-in-list`, `insert-result-column-name`, `insert-visible-column-list`, opt-in OSC 52 `copy-row-json`), structured column filtering (`/` predicates with `^prefix`/`$suffix`/`empty`/`!empty`/`min..max`, `!negation`, `col:null`, numeric ops, `filter-by-cell`, composable `exclude-by-cell`, `filter-column-null`, `filter-column-not-null`, `clear-result-filter`), frozen and hidden columns (`Ctrl+K g`), expanded row inspection (`Ctrl+K x`), structured tree inspection of JSONB, arrays, ranges, PostGIS geometry/geography, and pgvector types (`Ctrl+K i`), optimistic cell-update conflict guards (`Ctrl+K u`), and pinned in-memory result-set A/B diffing (`pin-result`, `compare-result`, `ignatius result-diff`).
- Use the **Palette** key in the idle footer when mouse capture is off, or click **Palette** or **Menu** in the header when it is on. Choose **Prepare psql command**, search by intent, preview the exact command and its destination, and use the displayed **Stage** key. **Remove psql command** reviews and removes a standalone command or trailing watch in one undoable edit. Scroll to the end of a long review to reach the **Remove command** key. **Remove saved query** shows the active Close and selected Keep or Move key in the compact review. Move takes the reviewed file to its recoverable `.removed` sibling.
- In the snippet library (`Ctrl+K ;`), Enter inserts the selected SQL at the caret as one undoable edit. Press `n` to open it in a new tab. If all 16 tabs are in use, the library keeps the selection and asks you to close a tab first.
- In the snippet library, press `a` to save the current editor as a new snippet or `d` to review moving a user snippet to its `.removed` sibling. If a saved query or snippet changes after the preview loads, reopen its library to review the updated file before removing it.
- Removal reviews wrap command text and filenames using terminal cell widths. Resize when prompted so the full filename fits before moving a saved query or snippet. If redaction hides part of the filename, the review offers Keep only.
- At 40x8, **Prepare psql command** shows its active **Close** key even when the filter has no matches.
- Enter with no match keeps the search active in **Prepare psql command**, **Saved queries** and **Remove saved query**.
- An interrupted PostgreSQL batch keeps its completed results. The workbench shows the unknown statement and transaction outcomes at compact sizes. The diagnostic details retain any SQLSTATE delivered by PostgreSQL.
- At the minimum terminal height, Results makes space for a data row beneath the column names when warnings and notices leave room.
- The idle workbench adapts to the current terminal size if it misses a resize notification.
- At 40x8, **Open a saved query** keeps two choices in view when available. Long names show both ends, and search uses the whole name.
- If a saved SQL file changes after the list loads, reopen the list and select the current version.
- The idle editor border shows the active tab's **Save default** for the saved-query library. The Save prompt shows the active confirm and Cancel keys. If a pending Open changes the active editor while Save is open, reopen Save from the intended tab.
- When a name is invalid, Save keeps the field open and shows how to correct it. Move the caret with the arrow keys or click in the field, then correct the name and confirm again.
- Save creates an unused name or updates the version already associated with the tab. An occupied or changed destination opens a filename review. **Edit name** returns to the field with the name intact. Select **Replace file** and use the displayed **Replace** control to confirm.
- Query plans, estimated (`Ctrl+K l`) or measured (`Ctrl+K a`) with KPI strip and exclusive self-time bottleneck micro-bars (`plan-jump-hotspot`, `plan-jump-mismatch`, `plan-jump-seq-scan`, `plan-jump-nested-loop`, `plan-jump-index-scan`, `plan-jump-parallel`, `plan-jump-sort`, `plan-jump-hash`, `plan-jump-buffer-read`, `plan-jump-cte`, `plan-jump-bitmap-scan`, `plan-jump-aggregate`, `plan-jump-merge-join`, `plan-jump-materialize`, `plan-jump-append`, `plan-jump-limit`, `plan-jump-modify-table`, `plan-jump-function-scan`, `plan-jump-tid-scan`, `plan-jump-window`, `plan-jump-multi-loop`, `plan-jump-subquery-scan`, `plan-jump-setop`, `plan-jump-lock-rows`, `plan-jump-values-scan`, `plan-jump-unique`, `plan-jump-result`, `plan-jump-project-set`, `plan-jump-recursive-union`, `plan-jump-worktable-scan`, `plan-jump-sample-scan`, `plan-jump-table-function`, `plan-jump-group`, `plan-jump-memoize`, `plan-jump-incremental-sort`, `plan-jump-subplan`, `plan-jump-index-only-scan`, `plan-jump-gather`, `plan-jump-merge-append`, `plan-jump-anti-join`, `plan-jump-semi-join`, `plan-jump-outer-join`, `plan-jump-heap-fetches`, `plan-jump-lossy-bitmap`, `plan-jump-worker-shortfall`, `plan-jump-never-executed`, `plan-jump-disk-spill`, `plan-jump-filter-discard`, `plan-expand-all`, `plan-collapse-all`, opt-in OSC 52 `copy-plan-summary`, `copy-plan-node`, `copy-plan-markdown`, `copy-plan-json`, `copy-plan-csv`, `copy-plan-tsv`, `copy-plan-yaml`, `copy-plan-ndjson`, `copy-plan-mermaid`, `copy-plan-dot`, `copy-plan-toml`, `copy-plan-xml`, `copy-plan-html`, `copy-plan-ascii`, and `copy-plan-tree`), plus extended `EXPLAIN (BUFFERS, WAL)` A/B plan comparison (`Ctrl+K /`, `ignatius plan-diff`).

**Schema and data**

- Terminal ER diagrams (`Ctrl+K m`) and deterministic Mermaid, DOT, SVG, ASCII, and Unicode exports (`ignatius diagram`). `026-schema-er-diagrams`
- Deterministic DDL for schemas and objects (`Ctrl+K d`, `ignatius ddl`), with Toggle DROP and Load in Editor inside the definition viewer. `027-deep-catalog-and-ddl-generator`
- Streaming `COPY` import and export (`Ctrl+K <`, `ignatius import`, `ignatius export`) and credential-safe `pg_dump` / `pg_restore` orchestration (`ignatius backup`, `ignatius restore`). `028-data-import-export-and-backup`
- Guided schema comparison and transactional migration scripts (`Ctrl+K k`, `ignatius diff`). `030-visual-schema-designer-and-migrations`
- Keyset-paginated data browser with reviewed multi-row CRUD (`Ctrl+K _`, `ignatius browse`), PII masking rules (`Ctrl+K )`, `ignatius mask-rules`), cross-database sync (`Ctrl+K |`, `ignatius sync`), and deterministic synthetic seeding (`Ctrl+K +`, `ignatius seed`).

**Operating a server**

- Live server activity, lock blocker chains, and health (`Ctrl+K j`, `ignatius activity`). `029-server-activity-and-locks-dashboard`
- Role inheritance, privilege ACL matrix, and row-level security auditing (`Ctrl+K t`, `ignatius audit`). `031-roles-privileges-and-rls-auditor`
- PL/pgSQL routine runner and profiler inside savepoint rollback (`Ctrl+K (`, `ignatius run-routine`, `ignatius profile-routine`). `032-plpgsql-routine-runner-and-profiler`
- Asynchronous `LISTEN`/`NOTIFY` stream monitor and guarded `VACUUM`/`ANALYZE`/`REINDEX` maintenance (`Ctrl+K >`, `ignatius listen`, `ignatius notify`, `ignatius maintain`). `033-listen-notify-and-maintenance-ops`
- Statement statistics (`Ctrl+K %`), index/bloat diagnostics (`Ctrl+K ^`), WAL and checkpoint telemetry (`Ctrl+K &`), connection pools (`Ctrl+K *`), logical replication and slots (`Ctrl+K #`), and server settings, HBA rules, extensions, and FDWs (`Ctrl+K @`).

**Automation**

- Offline SQL linter with SARIF output (`Ctrl+K !`, `ignatius lint`), checksummed migrations (`ignatius migrate`), and generated data dictionaries (`ignatius docs`).
- Retention/growth audits (`ignatius growth`), partition lifecycle planning (`ignatius partition`), and scratch-database restore drills (`ignatius restore-drill`).
- Cancellable A/B benchmarks rolled back by default (`Ctrl+K '`, `ignatius bench`), SHA-256 schema snapshots with CI drift gates (`Ctrl+K "`, `ignatius snapshot`), SQL Markdown runbooks with dry-run write guards (`Ctrl+K ?`, `ignatius runbook`), private plan history (`ignatius plan-history`), and read-only multi-profile fleet comparisons (`ignatius fleet`).

</details>

### Themes

`atelier` (default; warm obsidian-espresso dark), `paper` (warm archival rag-paper light), `material` (cool tonal dark), `field-industrial` (matte anodized slate), `dark` (midnight), `light` (crisp daylight), and `high-contrast` (black with 7:1+ ink). `auto` probes terminal background luminance via OSC 11, and `[theme]` lets you extend any built-in palette. Browse `Theme: ...` in `Ctrl+P` to preview any theme live inside the palette before applying it. All non-border tokens across all seven palettes pass `>= 4.5:1` contrast across all four surface tiers (`Surface`, `SurfacePane`, `SurfaceAlt`, `SurfaceOverlay`). At 16 colours or `NO_COLOR`, surface backgrounds stay transparent and words carry every distinction. See [theme tokens](docs/design/theme-tokens.md).

### Plain Mode

`ignatius --plain connect "$DATABASE_URL"` starts a line-oriented interactive mode with no alternate screen, colour, or box drawing, built for screen readers, `TERM=dumb`, and pipes while preserving every production safeguard and transaction cue.

---

## Documentation

- [Product vision](docs/product/vision.md): the problem, principles, and built-in guardrails
- [Compatibility](docs/support/compatibility.md): supported PostgreSQL versions, terminals, platforms, and open acceptance boundaries
- [Keymap](docs/design/keymap.md): every binding, chord, and mouse gesture
- [Diagnostics](docs/support/diagnostics.md): reading server errors and exit codes
- [Data handling](docs/security/data-handling.md) and [threat model](docs/security/threat-model.md): local persistence, privacy, and secret boundaries
- [Icons and motion](docs/design/icons-and-motion.md) and [theme tokens](docs/design/theme-tokens.md): visual hierarchy, contrast guarantees, and bounded motion grammar
- [Local development](docs/operations/local-development.md) and [verification](docs/operations/verification.md): the practice database, `cargo xtask verify`, and `cargo xtask security`
- [Release operations](docs/operations/release.md): release checklist and open ADR-0008 owner gates
- [Status](docs/status.md): current wave ledger and unverified gates
- [Contributing](CONTRIBUTING.md) and [security policy](SECURITY.md)

## License

Apache-2.0. See [LICENSE](LICENSE).
