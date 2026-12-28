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
- **Neighbours**: everything that asks where a statement ends uses this one function:
  `query`, plain mode, Run, Run Statement, `runbook`, `lint`, the outline, the
  history export and the rewrites of a statement.
- **Changes with it**: the production question is about one structural change, as for a
  rule with one action. It used to judge each action as a statement of its own.
- **Verification**: `tests/rule_actions_contract.rs`, and unit tests beside the lexer.
  Full suite, screens and QA: recorded in the pull request.
