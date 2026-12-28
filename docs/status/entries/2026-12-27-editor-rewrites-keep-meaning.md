# The editor's rewrites keep what a statement means - 27 December 2026

- **What was wrong**: the weekly bug hunt ran generated SQL as typed and as rewritten
  against PostgreSQL 18. Several rewrites changed it. Formatting turned `0x1F` into
  `0 x1F`. Formatting, minifying, comment stripping and wrapping each found the pieces of
  SQL with a scanner of its own, and each scanner knew fewer of PostgreSQL's rules than
  the one that finds statement boundaries.
- **What changed**: `src/query/lexer.rs` says what one piece of SQL is, and those rewrites
  and the colouring ask it. A rewrite that adds or removes line breaks does so only
  between pieces.
- **Run sends a little more**: a no-break space at either end of a statement used to be
  dropped. It is now sent, as `psql` sends it, and the server can refuse it.
- **Another change of behaviour**: `NOT VALID` can now be toggled on a constraint named with
  `U&"..."`. It was refused because that name was read as three words.
- **Tests**: `tests/sql_rewrite_fuzz_contract.rs` checks every rewrite that keeps the
  values of a statement, without a server. `tests/sql_rewrite_server_contract.rs` compares
  the server's answers. Both use a fixed seed; set `IGNATIUS_FUZZ_SEED` for other cases.
  `tests/qa_editor_rewrites_contract.rs` holds the cases of a separate QA pass, the caret
  and the time a long run of one character takes among them.
- **Kept on purpose**: a comment between two lines of one continued string is part of that
  string, so removing comments leaves it.
- **Still open**: `src/query/update.rs`, `src/query/completion.rs` and
  `src/metacommand/mod.rs` still scan for themselves. They were not fuzzed against the
  server.
- **Verification**: recorded in the pull request.
