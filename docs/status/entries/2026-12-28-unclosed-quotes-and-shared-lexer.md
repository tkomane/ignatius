# Unclosed quotes and one reading of SQL - 28 December 2026

- **What was wrong**: Run on `SELECT "` never ended. The check for an updatable result cut
  the text between the quotes, and without a closing quote the range was backwards or fell
  inside a character. The panic ended the worker before it could report, so the workbench
  stayed at "Running".
- **What changed**: `src/query/update.rs` refuses a quote, `$$` text or comment that does
  not close, and the server's own error is shown.
- **Same cause elsewhere**: parameter discovery and the check of a `browse` filter each read
  SQL in their own way. Both now use `query::lexer`, so a slice such as `a[x:E'2'::int]`
  holds no parameter, and `note = 'a;b'` is a valid filter.
- **`--insert-table`**: `public.orders` was quoted as one name. It is now read as
  `schema.name`, as every other command reads a table.
- **`plan-history capture`** applies the same check for a second statement as `bench` and `plan-diff`.
- **Verification**: unit tests beside each module, and
  `tests/qa_query_safety_contract.rs`. Full suite and QA: recorded in the pull request.
