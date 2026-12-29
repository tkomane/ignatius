# One xtask for the release notes test - 29 December 2026

- **What was wrong**: `tests/release_notes_contract.rs` sometimes failed with `Killed: 9` or
  hung on a Mac, when it ran without `IGNATIUS_XTASK_BIN`. `cargo xtask verify` and CI set
  that variable and were not affected.
- **Why**: on macOS cargo copies the program into place again on every `cargo xtask`, also
  when there is nothing to build. The tests run side by side, and each called it through
  `release-notes/validate.sh`. One call replaced the program while another started it.
- **How that was shown**: each of three calls in a row left a new file. Of 147 calls, eight
  at a time, 9 were killed. The same program called directly ran 8,684 times without a
  fault. A test process that hung since 28 December stood in the loader of macOS, and its
  file had been replaced two seconds after it started.
- **What changed**: the test builds `xtask` once and hands it to the script, as `verify`
  does. The script is unchanged. The other tests that call `cargo xtask` do it one at a time,
  or run on Linux only.
- **Still so**: several `cargo xtask` commands started at once by hand in one checkout can
  hit the same fault on a Mac.
