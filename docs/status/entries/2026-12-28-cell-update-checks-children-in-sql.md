# A cell update re-checks for inheritance children inside the SQL - 28 December 2026

- **What was wrong**: `Ctrl+K u` in the Results pane checked for inheritance children during
  the metadata lookup, but did not check again inside the generated `UPDATE`. A child table
  attached between the lookup and confirmation could still be modified by the `UPDATE`.
- **What changed**: `NO_INHERITANCE_CHILDREN_SQL` in `src/query/update.rs` is now the single
  predicate shared by the metadata lookup (`src/postgres/metadata.rs`), guarded cell edits
  (`e` in the cell inspector), and plain cell updates (`Ctrl+K u`). Plain cell updates now
  re-check `pg_catalog.pg_class` via `pg_catalog.to_regclass(:__ignatius_relation)` (not row
  `tableoid`, which would still match a child row) inside the `UPDATE ... WHERE` clause, so
  a child added during review causes the `UPDATE` to match 0 rows instead of modifying the
  parent or child. The review modal displays the exact bound SQL statement and notes the
  inheritance check, and the 0-row notice notes that a child table may have been attached
  concurrently.
- **Verification**: recorded in the pull request.
