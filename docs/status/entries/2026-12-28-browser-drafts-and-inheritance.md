# The data browser drafts no statement that reaches a child's row - 28 December 2026

- **What was wrong**: on a table with inheritance children, `Enter` and `d` in the data
  browser drafted `UPDATE` and `DELETE ... WHERE id = 2`. The key belongs to the parent
  alone, so the statement also reached a child's row with that key. Found while the paging of
  such tables was fixed ([entry](2026-12-28-shared-keys-and-dropped-objects.md)).
- **What changed**: the page carries how many rows one key can name (`key_reach` in
  `BrowsePage`), and the draft is refused unless it is one. The message points
  to `ONLY`, which keeps a statement away from the children. A child without children of
  its own, and a partitioned table, are drafted as before.
- **Why not draft `ONLY`**: a row on the page can belong to a child, and `ONLY` would then
  change the parent's row of that key, or nothing.
- **Still open**: the Results pane can still reach a child's row, with its keyed `UPDATE` and
  `DELETE` drafts and its cell update (`Ctrl+K u`). Only an edit with `e` in the cell
  inspector checks for children. Also, a child that is added after the page was read is not
  noticed until the page is read again.
- **Verification**: recorded in the pull request.
