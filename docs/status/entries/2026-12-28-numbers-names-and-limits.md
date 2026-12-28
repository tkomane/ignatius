# Right order, right server and whole reports - 28 December 2026

- **What was wrong**, each reproduced on `main` at `7c0c863` against PostgreSQL 18.7 and,
  where the server matters, 14.25:
  - **Wrong answers**: the grid sorted 0.5 before 0, and a column with numbers and words
    had no single order, which could also end the client. Analytics and the drafted
    `BETWEEN` gave a wrong smallest value when a column held `NaN` or `Infinity`. With a
    repeated line in `pg_service.conf`, `psql` reached one server and this client another.
    The data browser opened `public.orders` when no table was selected.
  - **Scripts that failed or gave too much**: the policy script created a policy that
    exists. The grant script gave the grant option to every privilege. The SQL export of
    the history had no `;` between statements.
  - **Connections that failed**: `connect_timeout=0`, and a password pasted with its line
    break. A `connect_timeout` that is no number was ignored.
  - **Misleading text**: notifications shown again on each `r`, a `VALUES` list and JSON
    reports that were cut short without saying so, and foreign keys drawn the wrong way
    round in Mermaid.
- **What changed**: each is fixed at its cause, with a test that fails without the fix. One
  type, `NumberKey`, now holds PostgreSQL's order of numbers for the sort, the analytics
  and `BETWEEN`.
- **Behaviour change for scripts**: a `connect_timeout` that `psql` refuses is refused here
  too. The first of two equal lines in a service file counts. The JSON of `audit` and
  `activity` has new fields and keeps the old ones.
- **This closes** the open point on `r` in the pub/sub screen from the
  [entry on listen, export and restore-drill](2026-12-28-listen-export-and-restore-drill.md).
- **Still open**:
  - In the data browser, `s` sorts by the first column you chose until you close it.
  - The pub/sub screen listens only to `events`, and sends an empty payload. After you
    close and open it, it does not list a channel that is still listened to.
  - The mean and the percentiles in analytics leave out `NaN` and `Infinity`, where `avg`
    in PostgreSQL gives `NaN` or `Infinity`.
  - Values of `money` and `interval` are ordered as text by the sort, the analytics and
    `BETWEEN`: `$10.00` stands before `$2.00`.
  - Asked by a role that is no superuser, the grants in `ignatius audit` hold only what
    that role gave or got, and the report does not say so.
- **Verification**: recorded in the pull request.
