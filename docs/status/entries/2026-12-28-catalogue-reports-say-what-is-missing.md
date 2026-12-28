# Catalogue reports say what is missing - 28 December 2026

- **Schema names**: several catalogue queries compared them without case, so `App` and
  `app` were one schema. A name that no schema has is now refused, as `ddl` and `docs` do,
  because an empty report looks like a clean one.
- **Diagrams and docs**: only a complete, valid unique index makes a relation one-to-one. A
  column with several foreign keys keeps them all.
- **Cut lists**: telemetry, pools and foreign servers are read with one row more than is
  shown, and the report says when that row was there.
- **Completion**: the catalogue has upper limits and says when it met one. Its three queries
  run one after another on purpose: sent together, one `Ctrl+C` stopped only the first and
  the others waited behind the same lock.
- **Not reached**: the counts of PgBouncer's `SHOW POOLS` are now decoded in every type that
  it sends, but `pool-stats` still cannot connect to that admin console, as the
  compatibility page says.
- **Verification**: unit tests beside each module. Full suite and QA: recorded in the pull
  request.
