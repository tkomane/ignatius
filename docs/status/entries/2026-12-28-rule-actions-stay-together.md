# The actions of a rule stay together - 28 December 2026

- **What was wrong**: `CREATE RULE ... DO ALSO (...; ...)` was split at the semicolons
  between its actions, and the rule failed.
- **Worse than the page said**: plain mode reads line by line and goes on after an error.
  With each action on a line of its own, the first and the last piece failed and those
  between them ran. Reproduced on `main` (`b75f353`) with PostgreSQL 18.7: a
  `DELETE FROM rule_kept;` in the middle emptied that table at once. Run Statement in the
  workbench sent only the action under the caret.
- **What changed**: `Nesting` in `src/query/statements.rs`, which already followed a
  `BEGIN ATOMIC` body, counts the parentheses of `CREATE [OR REPLACE] RULE`. A semicolon
  inside them belongs to the statement. PostgreSQL's grammar has no third such place.
- **Only in a rule**: `psql` holds a semicolon back in every open parenthesis. Here a
  half-typed `SELECT (1;` still ends there, so that it does not take in the rest of the
  editor.
- **Neighbours**: `query`, plain mode, Run, Run Statement, `runbook`, `lint`, the outline,
  the history export and the rewrites of a statement share this function, so none
  needed a change of its own. The script that `ignatius ddl` writes for such a rule now
  runs again. Completion looks for semicolons itself and stays as it was: each action has
  names of its own.
- **Changes with it**: each action used to be judged as a statement of its own. Now a rule
  counts as one structural change, as a rule with one action did. On production it asks
  for `yes` and no longer for the database name because of a `DELETE` in it. `lint` no
  longer reports a `DELETE` or `UPDATE` without `WHERE` there, so a check that failed for
  that alone now passes.
- **Verification**: `tests/rule_actions_contract.rs`, and unit tests beside the lexer.
  Full suite, screens and QA: recorded in the pull request.
