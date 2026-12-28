# A cell update reaches no child table - 28 December 2026

- **What was wrong**: on a table with inheritance children, `Ctrl+K u` in the Results pane
  wrote `UPDATE ... WHERE id = 1`. The key belongs to the parent alone, so a child's row with
  that key and the same old value changed too: "2 row(s) affected". Found by the QA of the
  same fault in the data browser ([entry](2026-12-28-browser-drafts-and-inheritance.md)).
- **What changed**: the lookup that runs before you type a value refuses such a table. A
  child without children of its own, and a partitioned table, are updated as before.
- **Left as it is**: "UPDATE statement for" and "delete row" in the palette draft by the
  column that you select, which need not be a key, on any table. They are drafts and say
  nothing about how many rows they reach.
- **Still open**: a child that is added between the lookup and the run is not noticed. An
  edit with `e` in the cell inspector checks again inside the `UPDATE`.
- **Verification**: recorded in the pull request.
