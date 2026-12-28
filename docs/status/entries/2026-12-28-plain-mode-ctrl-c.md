# Ctrl+C in plain mode drops what was typed - 28 December 2026

- **What was wrong**: a tester with real Linux terminals pressed `Ctrl+C` at a plain mode
  prompt. Before the first statement that ended the client. After it, nothing happened and
  nothing was said, so `DELETE FROM t`, `Ctrl+C`, Enter, `;` ran the `DELETE`. The first
  statement installs a listener for the signal, and from then on the signal no longer
  ended the client or stopped the read at the prompt.
- **What changed**: at a terminal, plain mode reads its lines on a thread of their own and
  waits for a line or for `Ctrl+C`. At a prompt, `Ctrl+C` drops every line of the
  unfinished statement, says so and names `\q`. At the production question and at a hidden
  value nothing is sent. While `\complete` reads the schema, `Ctrl+C` cancels that read and
  drops the statement. A line that was read just before `Ctrl+C` is dropped too. A running
  statement is cancelled as before, and an open transaction stays open.
- **Keys that come together**: a connection that stalls can deliver `Ctrl+C`, `;` and Enter
  at once, and the line can then overtake the signal. At a terminal a complete statement
  therefore waits 10 milliseconds for a `Ctrl+C` before it is sent. Without that wait the
  dropped `DELETE` ran in about one try out of five.
- **What did not change**: input from a pipe or file, `SIGTERM`, and the password prompt.
  Inside a started statement `\q` and `\?` are still SQL; the help now says how to get out.
- **Verification**: `tests/plain_ctrl_c_contract.rs` presses `Ctrl+C` on a real
  pseudo-terminal, before and after a first statement, and counts the rows that the
  `DELETE` would have removed. It passes on PostgreSQL 18 and 14, and fails with the
  program from before the change. `tests/qa_plain_ctrl_c_contract.rs` sends keys together
  with `Ctrl+C`, answers hidden questions after it, holds up `\complete` with a lock, and
  ends the client by `SIGTERM` and by closing the terminal. Both run in CI on every
  supported PostgreSQL version.
- **Still open**: Windows. The code uses the console event for `Ctrl+C`, which nobody has
  pressed there in plain mode yet.
