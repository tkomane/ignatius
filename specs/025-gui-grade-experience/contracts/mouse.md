# Contract: Mouse - the verb table

Pinned mouse behaviour. Every verb resolves through the pure
`region_at(model, area, col, row)` hit-region function and dispatches to
the same `Action` the keyboard emits. Anything not in this table changes
nothing. An implementer who needs a verb that is not here stops and
reports.

## Defaults and the capture trade

- `ui.mouse` defaults to `true` (a declared amendment of the previous
  default; the design-document mode table, its rationale and the two tests
  pinning the old default are updated in the same change).
- `ui.mouse = false` disables capture entirely; every capability remains
  reachable by keyboard, proven by running the interaction test set with
  the mouse off.
- Help and the compatibility documentation state: capture takes the
  terminal's own text selection; Shift plus selection restores it in the
  supported terminals; in-app copy remains the existing opt-in OSC 52
  route.
- Windows capture toggling goes through the console API as Crossterm
  already does; the restoration-order test asserts the Unix escape
  sequence and the shared mode ordering exactly as today.

## Verb table

Modifier column: `-` means no modifier; events with unlisted modifiers are
ignored. Ctrl+click is deliberately unbound everywhere: macOS reports
Ctrl+left-click as a right click, so binding either would make one gesture
mean two things.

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
| Overlay item | left Down | - | select that item in the current window | arrows |
| Overlay item | left double | - | accept that item, exactly as Enter | `Enter` |
| Workbench header Palette or Menu control | left Down | - | open the command palette | `Ctrl+P` or configured binding |
| Palette title Close or Keep control | left Down | - | dismiss the palette without accepting | `Esc` or configured binding |
| Ready psql Remove command action | left Down | - | remove the reviewed directive in one undoable edit | `Enter` or configured binding |
| Palette match row | ScrollDown / ScrollUp | - | move selection up to three visible matches per notch | arrows |
| Completion candidate | left Down | - | select the visible candidate | arrows |
| Completion candidate | left double | - | insert the candidate in one undoable edit | `Enter` |
| Completion popup | ScrollDown / ScrollUp | - | move selection up to three visible candidates per notch | arrows |
| Pane under pointer | ScrollDown / ScrollUp | - | scroll that pane three rows per notch; keyboard focus does not move | `PageDown` / `PageUp`, arrows |
| Results under pointer | ScrollDown / ScrollUp | Shift | scroll visible columns | the existing column scroll keys |
| Header, footer, borders outside the regions above | any | any | nothing | not applicable |
| Anywhere | right or middle button | any | nothing (no context menus in this feature) | not applicable |
| Anywhere | Moved (no button) | any | nothing | not applicable |

## Drag, wheel and double-click mechanics

- A drag is: left Down on a drag region (`VerticalSplit`,
  `HorizontalSplit` or `ColumnEdge { column }`), one or more `Drag(Left)`
  events, ended by `Up` or by any non-mouse user event (`Action`,
  `InputAtSize`, `Pasted` or `Resized`) or modal overlay that interrupts
  it.
- The `Up` event's button is not trusted (some terminals substitute Left);
  a drag ends on any `Up`.
- A drag that leaves the region or the window applies the clamped
  in-bounds position (`20..=60.min(body.width.saturating_sub(30))` for
  `VerticalSplit`, `3..=body.height.saturating_sub(3)` for
  `HorizontalSplit`, and `MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH` for
  `ColumnEdge`). A terminal resize during a drag cancels the drag and
  re-clamps every split.
- A double-click requires two left Down events on the same sidebar row,
  results cell, overlay item or visible completion candidate within 400 ms
  (`DOUBLE_CLICK_WINDOW`). Elapsed
  time enters the pure reducer in reports stamped by the terminal input
  reader. Busy redraws and event queue delays do not advance that clock.
  A third click starts a new
  count, and any non-mouse user input or click on a different region clears
  the tracker. Resizing, dragging, scrolling the popup or refreshing its
  candidates clears a pending completion click.
- A click on a visible sidebar row or results cell never scrolls the list,
  down or sideways, so both clicks of a pair land on the same row and column.
  After it the list scrolls only as far as the selection needs. When the
  selection reaches the bottom row, the list follows it again.
- After confirming psql removal with the pointer, follow-up clicks on the
  painted action area during the same 400 ms interval belong to that
  confirmation. The editor keeps focus and Undo is available immediately.
- A wheel event over a palette clears its pending double-click. The psql
  directive removal review uses the wheel to read the directive. The saved
  query removal confirmation changes its selected action with a click or
  navigation key.
- Wheel scrolling (`ScrollDown` / `ScrollUp` with no modifiers) over any
  pane interior steps that pane three rows per notch through the existing
  pane movement rules while preserving `model.focus`. `Shift` plus
  `ScrollDown` / `ScrollUp` over the results pane steps one visible column
  through `move_result_column` while preserving `model.focus`.

## Dispatch rule

`Message::Mouse { kind, column, row, modifiers }` is translated by the
pure reducer: `region_at` names the region, this table names the `Action`,
and the reducer handles that `Action` identically to its keyboard route.
Wheel and drag geometry (rows per notch, clamps) live in the reducer as
data so the table above stays the single description.
