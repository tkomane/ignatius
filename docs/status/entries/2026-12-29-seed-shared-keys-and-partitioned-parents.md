# Shared keys in seed, partitions in docs - 29 December 2026

- **What was wrong in `seed`**: a differential test against `0.1.0-rc.3` found more tables that
  version filled and `0.1.0-rc.4` refused: two composite foreign keys that share columns, two
  keys on the same columns, a deferred cycle, a key to the same row, and a child whose parent
  is left out of the run. `--rows 0` was refused as well.
- **What changed**: `src/seed/parents.rs` joins the parent rows of keys that share a column or
  a primary key before the first row is made. Row `i` prefers parent row `i`. Keys that count
  up hold the same numbers there, so every table that `0.1.0-rc.3` filled gets those rows
  again. Each combination is taken once where the primary key needs that.
- **Better than `0.1.0-rc.3`**: a separate table of tenants, where that version failed from
  three rows on, and keys that are not numbers.
- **Found by QA**: a key with a generated column was refused, although `0.1.0-rc.3` filled a
  subtype whose fixed kind both tables compute. The other columns now come from one parent,
  and a notice says that PostgreSQL computes the rest.
  A column that refers to its own table pointed at row 1, which does not exist when an empty
  table starts at a number of its parents. That first reference now stays empty, or points
  at its own row.
- **Said before an insert**: a table that gets fewer rows, a key that stays empty, and a parent
  that is not part of the run are notices. A key that no rows satisfy is refused and named.
- **Tables that hold rows already**: an insert lets the tables that a composite key connects
  go on from one common number. Before, two parents of different length got new rows that no
  child could combine.
- **Kept**: a script holds the same rows for a `--seed` as before for tables without composite
  foreign keys. So does an insert, except that such a parent can start at a higher number.
- **What was wrong in `docs`**: PostgreSQL keeps a copy of a foreign key for each partition of
  the table it points at. `docs`, `diagram`, the dependencies of an object and four queries
  that the workbench drafts listed the copies. They now list the declared key. A partition
  that has a key of its own still shows it.
- **Still open**: `snapshot` also records the copies. Leaving them out would report a change
  against every snapshot file that is already saved, so it was not touched here. The workbench
  screen for seeding does not show the notices.
- **Verification**: unit tests, and contract tests on PostgreSQL 18.7 and 14.25 that insert,
  insert again, and load the script with `psql`. The comparison with `0.1.0-rc.3`, the full
  suite and QA: recorded in the pull request.
