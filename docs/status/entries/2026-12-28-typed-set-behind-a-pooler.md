# Typed SQL warns when it reaches other clients of a pooler - 28 December 2026

- **What was wrong**: behind a proxy that pools by transaction, a typed `SET` stays on
  the server session, and the next client gets that session. The client's own controls
  were refused there, but typed SQL was sent without a word. Reproduced on `main`
  (`b784ee8`) with `ignatius query -c "SET work_mem = '77MB'"`: behind PgBouncer 1.22.0
  and Supavisor 2.10.6 the next four clients all had 77 MB.
- **The same fault beside it**: `RESET`, `set_config`, `SET ROLE`, `LISTEN`, `PREPARE`,
  `CREATE TEMP TABLE` and `pg_advisory_lock` left something in the same way.
- **What changed**: `query::session_state` reads each statement that ran and follows the
  transaction it ran in. Once something stays, the session asks the proxy, as
  it does for the client's own controls, and warns if other clients share the session. The
  workbench, plain mode, `query`, `analytics` and `runbook` show it, and so does
  `query --output`, also when the export stops early. In the JSON on stderr
  it is `shared_session_warning`. Nothing is refused, and the SQL is sent as before.
- **Why not false alarms**: there is no warning on a direct connection or a pool in session
  mode, after a rollback, for `SET LOCAL`, or for a setting that the proxy keeps for each
  client.
- **Other poolers**: Supavisor 2.10.6, PgCat 1.1 and Pgpool-II 4.3.7 were tried.
  [Results](../../support/compatibility.md#connection-poolers).
- **Still open**:
  - What `EXECUTE`, a function, a procedure or a `DO` block sets inside is not seen. The
    `export` command does not warn.
  - PgCat resets a `SET` after the transaction. The warning there says that it can reach
    others or be missing, and only the second happens.
  - A change of `client_encoding` is warned about although PgBouncer keeps it, because
    the driver always asks for UTF-8 and so cannot find out.
  - Odyssey, PgDog and Amazon RDS Proxy were not tried. PgDog's image is on a host that
    the environment does not reach.
- **Verification**: recorded in the pull request.
