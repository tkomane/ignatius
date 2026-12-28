# Typing in a large buffer - 28 December 2026

- **What was slow**: each key copied the whole undo history and searched the whole buffer
  for line breaks.
- **What changed**: undo steps share their text, and the line starts are kept up to date
  with each edit. Undo and redo hold up to 32 MiB each and always the newest step.
- **Also**: keyword checks and formatting allocate less, the 256-colour value of a colour is
  calculated instead of searched for, and an export writes in blocks of 64 KiB. The result
  is the same each time, and tests compare it with the old way.
- **Verification**: `tests/resource_bounds_contract.rs` holds a key below 100 ms. Full suite
  and QA: recorded in the pull request.
