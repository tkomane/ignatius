# Ctrl+C is listened for before a statement runs - 28 December 2026

- **What was wrong**: the test `a_signal_does_to_a_pipe_what_it_did_before` failed by chance on
  GitHub. The client starts to listen for Ctrl+C when it first looks at that wait, and it
  looked at the statement and at Ctrl+C in a random order. A statement that was already done
  at its first look left nobody listening, so the next Ctrl+C ended the client.
- **What changed**: Ctrl+C gets the first look, always.
- **What a repeat on GitHub showed**: with every processor busy, the test failed 3 times in
  400 before and never in 400 after.
  [Run](https://github.com/tkomane/ignatius/actions/runs/52238875149)
- **Verification**: recorded in the pull request.
