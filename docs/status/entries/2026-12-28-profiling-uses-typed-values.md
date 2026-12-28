# Profiling uses the values that were typed - 28 December 2026

- **What was wrong**: `p` in the routine runner called the routine with its defaults or `NULL`, whatever was set on the Arguments tab. A routine that refuses `NULL` could not be profiled. `ignatius profile-routine` had no way to pass a value.
- **Reproduced** on `c311570`: a function that raises an exception for `NULL` always reported "Sample call failed".
- **Cause**: `Session::profile_routine` made its sample call with an empty list of arguments.
- **What changed**:
  - `Effect::ProfileRoutine` carries the values, and `Session::profile_routine` uses them. It refuses an argument that no parameter takes, with the check that `run-routine` has.
  - The profile tab shows the sample call. A changed value clears the profile, as it already cleared the result, so a report never stands beside values it was not made with.
  - `profile-routine` has `-a`, read by the same code as that of `run-routine`.
- **Kept as it was**: the workbench makes the sample call on its read-only session, so a routine that writes still fails there. The command keeps its limit of 30 seconds.
- **Off the status page**: this gap, and the one about the detail and hint of a notice that [the change before this one](2026-12-28-notice-detail-and-hint.md) closed.
- **Verification**: recorded in the pull request.
