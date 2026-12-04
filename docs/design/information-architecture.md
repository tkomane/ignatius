# Information architecture

## The full layout, at 80x24 and wider

```text
  ◈ Ignatius:  ◉ app@pg-01:5432/orders  [PROD]   [READ ONLY]   │ [TX ACTIVE]   240 ms
╭  public › tables (18) ───────╮┏  Editor  line 4, column 18 [modified] [focused] ━━━━━━━┓
│▾  public                     │┃  1 SELECT customer_id, total, created_at               ┃
││ ▾  tables (18)              │┃  2 FROM orders                                         ┃
││ │   customers               │┃  3 WHERE created_at >= current_date - 7                ┃
││ │   orders                  │┃  4 ORDER BY created_at DESC;                           ┃
││ │ │ ◆ order_id  bigint, prim│┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛
││ │ │ ▪ total     numeric(12,2╭  Results  Completed  1,248 rows, 87 ms ─────────────────╮
││ ▸  views (4)                ││    customer_id │ total    │ created_at                │
││ ▸ ƒ functions (7)           ││ ──────────────────────────────────────────────────────│
│▸  reporting                  ││  1       10482 │  1245.00 │ 2026-08-15 08:14:22+02    │
│▸  locked  no permission      ││  2       10483 │   [null] │ 2026-08-15 09:02:11+02    │
╰──────────────────────────────╯╰────────────────────────────────────────────────────────╯
 Ready  "$user", public   Ctrl+R Run  Ctrl+T Statement  Ctrl+C Cancel  Ctrl+Q Quit  Ctrl+P Palette
```

Row 1 is the header: who you are connected to and how. Rows 2 to n are the two
panes. The last row is the footer: what the client is doing, and what to press.

## First frame and connecting shell

The connecting experience begins from frame 1:

- **Painted shell from frame 1**: The client renders the complete surface ladder,
  target summary, elapsed connection timer, and an immediate cancellation route
  (`Ctrl+C` or `Esc`).
- **Named connecting steps**: Progress advances through explicit, truthful
  connection phases (`resolving profile`, `acquiring credential`,
  `TLS handshake`, `server handshake`, `loading catalogue`). Steps that are not
  applicable to the current connection are skipped immediately without false
  progress or synthetic delays.
- **First connected frame**: As soon as the connection succeeds, the interface
  transitions smoothly into the workspace: focus lands in the editor pane, the
  first level of the database catalogue expands in the object tree, and the
  `Ctrl+R` execution hint appears in the footer.
- **Unconfigured startup**: When launched without an explicit target or profile,
  the client presents guided instructions advising the user to pass a connection
  target or define a profile in `config.toml`.

## What each region owns

**Object tree.** Schemas, their object groups with counts, the objects
themselves, and the columns of relations. Its title is the breadcrumb to whatever
is selected, so the path costs no extra row. Indent guides and chevrons make the
shape readable at a glance; the group labels carry the kind in words, so nothing
is lost when the icons are. When focused, the active row is highlighted with a
full-width selection bar across the entire sidebar width.

**Header.** Facts about the connection that change rarely but matter constantly:
product name, target, environment classification, a read-only posture, an open
or failed transaction, and the elapsed time of the last statement once it took
200 ms or more. Transport state is routine once connected and stays out of the
steady-state header; Connection details states it on demand. Nothing here is
about the current keystroke.

**Editor pane.** The SQL buffer, its cursor position, whether it has unsaved
edits, and whether it has focus. All four are in the title so the pane body is
only ever SQL.

Long lines use a derived horizontal view that follows the caret while keeping
the line-number and statement/error gutter fixed. Completion and editor hit
regions share the same sanitised display-cell mapping, including wide and
combining text. The title still names the source scalar column; viewing does
not rewrite SQL, wrap it into new source lines or create undo entries.

**Completion menu.** A static, cursor-adjacent overlay over the editor. It
opens with `Ctrl+K` followed by `Space`, from **Show schema completion** in the
palette, or with `Ctrl+Space` when the terminal forwards it. It shows the
current scope, candidate kind, schema or source, type/detail, visible and true
counts, catalogue freshness, and the keys that accept, dismiss, or move. A
full-width selection bar highlights the active candidate, while unselected
candidates carry kind-based semantic colouring. The menu uses local suggestions
and the loaded snapshot when available. `Enter` accepts the selection and
`Tab` moves focus between panes.

**Results pane.** Column headers, rows, and in the title the execution status and
summary. Below the headers, the viewport range line reports position with exact
precision: `rows M-N of Total retained` (qualifying when results are truncated or
filtered), and explicitly stating `0 rows returned` when a query yields an empty
set (never misleadingly reporting `rows 0-0`). A local sort is stated once,
with its qualifier, as `sorted by id ascending (local, retained rows only)`, and
an unsorted grid says `order: server`. When the pane is too narrow for every
fact, whole facts drop, least important first, rather than a word or a count
being cut. Truncation is stated in the summary, never implied by an absence.
When an error is present it replaces this pane, because an error is the result.
While a new query runs, any retained rows from a cancelled query are labelled
`Previous result`. A failed transaction shows `ROLLBACK` before diagnostic
details.

The same pane has a second shape, reached with `Ctrl+K x`: one row down the
screen, one column per line, with the names aligned. It exists because a grid
runs out of width long before a real table runs out of columns. The selected
column is marked there too, since Enter acts on it.

**Definition panel.** What an object is, in SQL, opened from the tree with
`Ctrl+K d`. Views, indexes and functions come from PostgreSQL's own renderers, so
what is shown is what will run. A table has no such renderer, so its description
is assembled from columns, constraints and indexes - and the panel says so, in
those words, because a description is not a script that recreates the object and
someone is going to copy it.

**Saved queries.** `Ctrl+K w` names the buffer and writes it; `Ctrl+K o` finds
one and opens it. They are `.sql` files in the saved-queries directory and
nothing about them is this product's format, which is the point: a query worth
keeping is worth being able to open somewhere else.

**Dependencies.** The same palette widget over what an object is used by and
what it depends on, opened with `Ctrl+K y`, each edge carrying the reason it is
an edge. It follows view rewrite rules and foreign keys, which are the
dependencies PostgreSQL records, and the overlay says that a function body's
reads are not among them. A list that hid its own limits would be worse than no
list.

**Cell inspector.** An overlay over everything else, opened with Enter on a cell.
It is where the client stops abbreviating: the column name, what the value is in
words, and the value itself wrapped to the pane and scrollable. A value's own
line breaks are kept; how many lines the pane made of it is stated as wrapped
lines, so a pane fact is never read as a value fact. This is the one place SQL
NULL, an empty string and the text `NULL` are distinguished by reading rather
than by knowing what the marker means.

**Connection details.** The command palette's `Connection and auth details`
entry opens a read-only trust surface. It expands the compressed header into the
target, database, role, environment, server-enforced posture, observed TLS
state, and cloud credential route. Entra, AWS, Google Cloud, and configured
providers use the same shape; provider arguments and tokens are not displayed,
and opening the surface performs no refresh or network request. The title keeps
`Esc to close` visible so the inspection state never becomes a trap.

**Footer.** Query status (`Ready`, `Running`, `Cancellation requested` or
`Query cancelled by server`), transaction state, the session's search path and
up to six key hints. At narrow widths, `Cancelled` leaves room for the full
transaction status. `Ready` sits beside a neutral idle mark, not a success mark,
because idle is not news. While an overlay owns input the hints are that
overlay's own keys in its own words, such as `Enter Choose`, `Up/Down Move` and
`Esc Close` for the palette; a prompt, confirmation or review offers only
`Esc Cancel`, because its acceptance wording belongs beside what is accepted.
The way out is the last overlay key a short rail gives up: movement goes
first, then the accept key, and the search path gives way before the dismissal
key.
The command palette fits between the header and footer. It shows the active
**Close** and **Choose** keys beside the search results when the footer omits
them. The filter and a match or empty message stay visible at 40x8.

## Narrow and small

- **Below 80x24**: one pane at a time, the focused one, with a shortened header
  carrying the environment, `[READ ONLY]` and any open or failed transaction
  first, then the database and which pane is focused. Panes are dropped
  deliberately rather than squeezed, and a safety marker is never clipped to
  make room.
- **Below 40x8**: three lines stating the current size, the required size, and
  `Run: ignatius query`. No layout is attempted.

## Focus

Focus is shown three ways at once: the pane title says `[focused]`, the border
becomes heavier, and the border takes the focus colour. The first two survive
with colour off, which is why the border weight changes rather than only its
colour.

## Pane splits and zoom

The workspace layout can be adjusted interactively during a session:

- **Keyboard and pointer routes**: Session-local adjustments use `Ctrl+K ,`
  (`shrink-pane`), `Ctrl+K .` (`grow-pane`), `Ctrl+K z` (`zoom-pane`), or direct
  mouse dragging of the vertical and horizontal split divider bars.
- **Sidebar bounds**: The object tree split adjusts in 2-cell increments, clamped
  between 20 and 60 columns (leaving at least 30 columns for the main workspace).
- **Editor and results bounds**: The horizontal split between the editor and
  results panes adjusts in 1-row increments, enforcing a minimum height of 3 rows
  for both panes.
- **Zoom**: `Ctrl+K z` zooms the focused pane to fill the entire body area;
  repeating the command or pressing a split key restores the exact pre-zoom
  layout.
- **Compact terminal feedback**: When terminal dimensions are constrained below
  80x24 (single-pane compact mode), attempting to adjust splits or zoom displays
  the informative notice: `"Layout is already single-pane at this terminal size."`.

## Overlays

Command palette overlays occupy 80% of terminal height with the text input field
pinned at the top. The active item in the list column carries a full-width selection bar.

Overlays that display inspectable resources (definitions, saved queries,
connection profiles, query history, and dependencies) use a preview-bearing split layout:
40% left-hand list for item selection and 60% right-hand preview panel. Previews
are assembled entirely from retained session data with zero network calls or
query executions. Saved queries and query history feature syntax-highlighted SQL
in the 60% right-hand preview pane. The query plan explorer overlay similarly uses
full-width selection bars across its hierarchical plan tree. For other purposes,
overlays span the full dialog width. On terminals narrower than 80 columns, the
preview panel is omitted cleanly to keep the selection list usable.

Help is centred, lists every binding with its description, and says `Esc to
close` in its own title. The connection details surface is a second, read-only
overlay for inspecting trust facts; it also keeps `Esc to close` visible and
swallows edits until dismissed. Other overlays are purpose-specific panels for
definitions, dependencies, saved queries, cell inspection, confirmations, and
credential prompts. Each has one clear dismissal path, and no confirmation
dialog exists for harmless actions.
