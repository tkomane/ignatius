# Catalogue reports say what is missing - 28 December 2026

- **PgBouncer counts**: `SHOW POOLS` sends `int8`, `int4`, `int2` or text by version. Only
  `int8` was read and the rest became 0.
- **Schema names**: several catalogue queries compared them without case, so `App` and
  `app` were one schema.
- **Diagrams and docs**: only a complete, valid unique index makes a relation one-to-one. A
  column with several foreign keys keeps them all.
- **Cut lists**: telemetry, pools and foreign servers are read with one row more than is
  shown, and the report says when that row was there.
- **Completion**: the catalogue has upper limits and says when it met one. Its three queries
  run one after another on purpose: sent together, one `Ctrl+C` stopped only the first and
  the others waited behind the same lock.
- **Verification**: unit tests beside each module. Full suite and QA: recorded in the pull
  request.
