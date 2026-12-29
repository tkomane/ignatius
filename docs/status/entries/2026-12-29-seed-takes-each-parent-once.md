# Seed takes each parent once - 29 December 2026

- **What was wrong**: since `0.1.0-rc.4`, `ignatius seed --insert` failed on a table whose
  primary key is a composite foreign key. Each row drew a parent at random, so two rows got
  the same one. PostgreSQL refused the repeated key and the whole run was rolled back. The
  code of `0.1.0-rc.3` filled such tables when the key was made of integers, because it
  counted each column up.
- **What changed**: when a composite foreign key is part of the primary key, each parent is
  taken once. That holds for a table that joins two others by such keys, too.
- **Kept**: a table without such a key gets the same rows for a `--seed` as in
  `0.1.0-rc.4`, unless it refers to a table that has one. A key to its own table still draws
  from the rows above in the printed script.
- **Faster**: the parents are looked through once for each table and not for each row.
- **Still open**: a unique constraint beside the primary key can still be violated, and so
  can a primary key that holds only a part of the foreign key when the parents share those
  values. The compatibility page says both.
- **Verification**: a unit test with 20 seeds, and tables of a real server. Full suite and
  QA: recorded in the pull request.
