# Join tables in seed, and flags that hold - 30 December 2026

- **Join tables**: `ignatius seed` drew each foreign key of one column by itself, so two rows
  of a join table could get the same primary key, and PostgreSQL refused the whole run. Such
  a row now takes the next free combination of parents. If none is left, the table gets fewer
  rows and a notice says so. A run without a repeated key gives the same rows as before.
- **Flags**: `--environment` and `--read-only` were dropped when the same profile was chosen
  again in the connection picker. They now hold for the server and database they were given
  for. Another profile speaks for itself.
- **Still open**: a parent that `--table` leaves out counts as the one value `1`. The other
  flags of the command line, such as `--sslmode`, still end with the first connection.
- **Verification**: unit tests with 40 seeds, inserts and scripts on PostgreSQL 18 and 14,
  and the workbench in a terminal. Full suite and QA: recorded in the pull request.
