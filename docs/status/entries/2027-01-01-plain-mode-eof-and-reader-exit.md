# Plain mode runs a trailing statement at EOF and exits non-zero on reader faults - 1 January 2027

- **What was wrong**:
  1. When piped input ended with SQL that had no trailing semicolon, plain mode returned `Ok(ExitCode::Success)` and silently dropped the buffered statement.
  2. When the plain-mode terminal reader thread exited unexpectedly (for example on a panic) without sending an explicit EOF, `Terminal::next` mapped channel closure to `Typed::End`, so plain mode exited with code `0`. At the production confirmation prompt, `Typed::Line(Err(_))` was also swallowed with `unwrap_or_default()`.
- **What changed**:
  - `src/query/statements.rs`: exposed `Scan::statements` as `pub(crate)`.
  - `src/cli/plain.rs`: added `EofInput` and `Reader::finish()`, and updated `Reader::feed()` to wait while `scan.closed` is false (so a trailing unclosed block comment after `;` is not sent immediately). On `Typed::End` from a stream (pipe/file), plain mode now flushes any trailing non-empty SQL through the exact same execution loop (production write confirmation, parameter refusal without a TTY, output splitting, error reporting, and history recording), skips whitespace and closed comments, and reports unclosed quotes, identifiers, dollar-quoted bodies, or block comments with exit code `7` (`ExitCode::Query`). Interactive `Ctrl+D` still leaves quietly without executing half-typed SQL.
  - `src/cli/plain/typed.rs` and `src/cli/plain.rs`: added `Typed::Failed`. `Terminal::next` now distinguishes an explicit `Some((_, None))` EOF from a closed response channel or dropped request channel (`Typed::Failed`). Plain mode returns exit code `70` (`ExitCode::Internal`) on `Typed::Failed` and on `Typed::Line(Err(_))` both at the main prompt and at the production confirmation prompt.
- **Verification**: recorded in the handoff message and PR.
