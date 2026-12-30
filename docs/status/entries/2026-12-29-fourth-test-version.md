# The fourth test version is prepared - 29 December 2026

- **Why**: `0.1.0-rc.3` hangs in the workbench on a statement that ends in one unclosed double
  quote, and quitting then loses the text ([entry](2026-12-28-unclosed-quotes-and-shared-lexer.md)).
  The owner approved a public `0.1.0-rc.4` to replace it, on 28 December 2026 at 23:09 SAST.
- **What changed**: the version, its notes and the recorded approval. Nothing in the program
  changed here.
- **Also in it, since `0.1.0-rc.3`**: a production check for runbooks and routine profiles
  ([entry](2026-12-28-production-and-read-only-guards.md)), reports that say what they leave out
  ([entry](2026-12-28-catalogue-reports-say-what-is-missing.md)), a clean start after a lost
  connection ([entry](2026-12-28-a-lost-connection-leaves-nothing-behind.md)), a readable
  question on quitting ([entry](2026-12-28-the-quit-question-is-readable.md)), a refused sync into
  a read-only database and a stopped task that says so
  ([entry](2026-12-28-a-stopped-worker-keeps-the-text.md)), a footer that tells the state of the
  connection ([entry](2026-12-28-a-truthful-footer-and-calmer-reviews.md)) and less work for each
  key in a large buffer ([entry](2026-12-28-typing-in-a-large-buffer.md)).
- **For scripts**: each line of that part of the notes was tried with the published
  `0.1.0-rc.3` and this version, side by side on PostgreSQL 18.7, the cut lists with 52
  databases, 51 pools, 55 waiting clients and 501 foreign servers.
- **Known faults**: the notes list the 20 that can mislead someone about data or safety, or stop
  a common task. The others are in
  [compatibility](https://github.com/tkomane/ignatius/blob/v0.1.0-rc.4/docs/support/compatibility.md#known-faults-of-010-rc4). Each was looked for in
  this version first, except these, which come from the documents or the code: the Azure and
  Google Cloud command-line tools on Windows, the console of PgBouncer, a killed export,
  a table dropped while a report runs, a comment inside a continued text, dim text, and a fault
  in the part of plain mode that reads its input.
- **Next**: tests on Apple silicon and a rehearsal of both release workflows on this commit. The
  signing rehearsal and the tag each need the owner's yes.
- **Later the same day**: tagged and built, then skipped and never published
  ([entry](2026-12-30-fifth-test-version.md)).
