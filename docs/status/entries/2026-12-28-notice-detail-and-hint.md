# The detail and hint of a notice are shown - 28 December 2026

- **What was wrong**: the client dropped the detail, hint and context of a notice when it arrived. `run-routine --format json` always had `null` for them. `query`, `maintain` and plain mode lost them the same way.
- **Reproduced** on `c311570` with PostgreSQL 18.7: a function with `RAISE NOTICE ... USING DETAIL, HINT` showed only its message.
- **What changed**:
  - `Notice` in `src/query/result.rs` keeps the three fields. `src/postgres/notices.rs` measures them before anything is copied. They have 1 MiB of their own, so a long detail or a deep call stack never pushes out a message.
  - `run-routine`, `profile-routine` and `maintain` say on stderr how many notices were omitted or shortened. Before, more than 256 were lost without a word. After a failed call, `run-routine` and `profile-routine` show the notices that came before the error on stderr. Neither did before.
  - After a statement with parameters, the private form of a notice drops them, because a detail can repeat a value.
  - `run-routine`, `profile-routine`, `query`, `maintain`, plain mode and the routine runner show the detail and hint. The context is in the JSON only, as `psql` shows it only for errors.
  - The profile tab of the routine runner did not list notices at all. It does now.
  - The routine runner shows the returned rows before the notices, because longer notices pushed them off an 80x24 screen. It counts the lines that do not fit, and an ellipsis marks a line that is wider than the screen.
- **Found by QA** in the first version: the call stack of a recursive routine used up the allowance, so `run-routine` showed 153 of 200 notices and said nothing. Long notices made the profile tab slow. In the second version, text with combining accents was cut without a mark, and the count after a failed sample call was wrong.
- **Limit**: the workbench Results pane still shows no server notices, which the [retention contract](../../../specs/001-foundation-vertical-slice/contracts/notice-retention.md) decided.
- **Verification**: `tests/notice_remarks_contract.rs` runs each command against a server. Full suite, screens and QA: recorded in the pull request.
