# The fourth test version is prepared - 28 December 2026

- **Why**: `0.1.0-rc.3` hangs in the workbench on a statement that ends in one unclosed double
  quote, and quitting then loses the text ([entry](2026-12-28-unclosed-quotes-and-shared-lexer.md)).
  The owner approved a public `0.1.0-rc.4` to replace it, on 28 December 2026 at 23:09 SAST.
- **What changed**: the version, its notes and the recorded approval. The licence texts are
  still right, because no dependency changed. Nothing in the program changed here.
- **Also in it, since `0.1.0-rc.3`**: a production check for runbooks and routine profiles
  ([entry](2026-12-28-production-and-read-only-guards.md)), reports that say what they leave out
  ([entry](2026-12-28-catalogue-reports-say-what-is-missing.md)), a clean start after a lost
  connection ([entry](2026-12-28-a-lost-connection-leaves-nothing-behind.md)) and a readable
  question on quitting ([entry](2026-12-28-the-quit-question-is-readable.md)).
- **For scripts**: each line of that part of the notes was tried with the published
  `0.1.0-rc.3` and this version, side by side on PostgreSQL 18.7. Only the cut of the pools,
  waiting clients and foreign servers was not: there the new fields were seen, and `false`.
- **Known faults**: the notes list every one that a user can meet, as the owner asked. Each was
  looked for in this version first, and those that are fixed by now are left out. The lines on
  the Azure and Google Cloud command-line tools on Windows and on the console of PgBouncer come
  from the [compatibility page](../../support/compatibility.md).
- **Next**: tests on Apple silicon and a rehearsal of both release workflows on this commit. The
  signing rehearsal and the tag each need the owner's yes.
