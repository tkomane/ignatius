# Typing in a large buffer - 28 December 2026

- **What was slow**: each key copied the whole undo history and searched the whole buffer
  for line breaks.
- **What changed**: undo steps share their text, and the line starts are kept up to date
  with each edit. Undo holds up to 32 MiB and always the newest step. Only a
  new change drops old steps. Undo and redo never do, so redo ends at the newest text.
- **Also**: keyword checks and formatting allocate less, the 256-colour value of a colour is
  calculated instead of searched for, and an export writes in blocks of 64 KiB. QA ran
  old and new code side by side on 40,000 generated texts, 2,000 runs of edits and every
  colour, and found no difference.
- **Verification**: `tests/resource_bounds_contract.rs` holds a key below 100 ms in an optimised build. Full suite
  and QA: recorded in the pull request.
