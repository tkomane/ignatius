# The counts above a screen go on in a second row - 28 December 2026

- **What was wrong**, seen on `main` at `1e4bffc` in tmux at 80x24, against PostgreSQL 18.7:
  the row of counts at the top of a report screen was one row at every width, and its end
  was cut without a sign. The server config lost `[FOREIGN SERVERS: 0]`. So did query
  performance (`SORT`), the index advisor (`UNINDEXED FK`, `HYPOPG`), WAL stats
  (`CHECKPOINTS` and two more), the connection pool (`ACTIVE` and three more), data masking,
  data sync and the test data generator. The snapshot,
  the two diffs, the benchmark and the data browser are as long once they hold changes,
  a failed gate or a long table name.
- **What changed**: `CapsuleBar` holds the capsules of such a row and wraps them between two
  capsules, as `hint_rows` does for the keys. All 21 screens that draw the row use it, and
  the wide ones look as before.
  - The seven screens with an empty row under the counts or tabs give that row to the
    second row of counts, so their lists keep their height. The others show one line less.
  - A value longer than the screen, such as a table name, ends in an ellipsis inside its bracket.
  - In a window too small for all rows, the last one says `+2 more`. A safety state such as
    `[GATE: FAILED]` or `[WRITES: ALLOWED]` is the last to go.
- **Verification**: recorded in the pull request.
