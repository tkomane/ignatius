# Keep what frames ask - 29 December 2026

The workbench worked out the same facts for every frame and most keys: which rows the
filter and the sort leave, how wide each column is, what the SQL in the editor says. With
many rows or a long buffer that was most of the time of a frame. The screen shows the
same as before.

Medians of a release build on an Apple silicon Mac, 12 columns, 120x40:

| What | Before | After |
| --- | --- | --- |
| Frame, 1,000 rows | 0.90 ms | 0.11 ms |
| Frame, 10,000 rows (the default limit) | 7.9 ms | 0.11 ms |
| Frame, 10,000 rows, sorted and filtered | 35 ms | 0.12 ms |
| Frame, 100,000 rows, sorted and filtered | 426 ms | 0.12 ms |
| Key, 10,000 rows, sorted and filtered | 3.4 ms | under 0.01 ms |
| Frame, 1,000 lines of SQL, text unchanged | 0.75 ms | 0.11 ms |
| Frame, 10,000 lines of SQL, text unchanged | 6.4 ms | 0.12 ms |

- **Results**: `ResultGridState` keeps the shown rows, the automatic widths, the
  alignment and the column statistics. Each is kept with what decides it and compared
  before use: the rows, the names and types of the columns, the filter and the sort. The
  rows of a result are now `Rows`, which reads like a `Vec` and takes a new version
  whenever it can have changed, so a refresh of the same shape is never mistaken for the
  last one.
- **Editor**: the text keeps its coloured runs and statement ranges, and forgets them
  whenever it can have changed. The footer uses them too: it read the whole buffer again.
- No colour or theme is kept, so a change of theme has nothing to follow.

## Still open

The first frame after an edit, a new result, filter or sort still does the work once:
about 6 ms for 10,000 lines of SQL. Completion reads the buffer for itself, also about
6 ms.

## How it was checked

- 36,900 frames of separate models had the same cells as on `main` before this change:
  every `Ctrl+K` screen alone and under help, palette, key guide and quit question, the
  caret at every offset of difficult SQL, and filters, sorts and hidden columns, from
  40x8 to 200x60, in three glyph tiers and four colour depths.
- One model that lived through 377 steps drew the same 1,508 frames too, in three themes:
  sorts of money, intervals and numbers, refreshes of the same shape with other values and
  types, a pinned result compared, and editor tabs that were split, switched, undone,
  replaced and recovered.
- The checks of the rows, the column types and the SQL text were taken out in turn. Each
  time a unit test failed and the comparison found other frames.
- Full gates and QA: recorded in the pull request.
