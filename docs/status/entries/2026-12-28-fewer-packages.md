# Fewer packages - 28 December 2026

- **What changed**: `ratatui` and `tracing-subscriber` come without the parts that Ignatius
  does not use. The dependency tree has 22 packages fewer, and 12 fewer are in the program.
- **Logging**: a direct comparison of the level replaces the library's filter. The same
  lines are written.
- **Documentation**: SQL formatting was described twice in the compatibility page, and the
  second text was out of date. One section is left.
- **Verification**: `src/diagnostics/logging/tests.rs`, and the check of the licence list.
  Full suite and QA: recorded in the pull request.
