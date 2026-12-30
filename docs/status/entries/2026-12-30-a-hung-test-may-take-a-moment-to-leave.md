# A hung test may take a moment to leave - 30 December 2026

- **What was wrong**: `a_test_that_hangs_is_a_failure_and_ends_with_the_time_limit` in
  `tests/qa_mac_check_contract.rs` failed in two of the three full runs of `5083499e` on
  29 December, and passed in the six other full runs of that day. The script it tests,
  `scripts/mac-check/guest.sh`, did its work.
- **Why**: the test asked `ps` once whether the killed program was gone. `ps` answered `?E`,
  which on macOS is a program that is already exiting. The test took it for a survivor.
- **What changed**: the test asks again every 10 ms, for 10 seconds at most, until the
  program is gone or waits only for its parent. A program that stays still fails the test.
- **How that was shown**: with a stand-in for `ps` that answers `?E` three times, the old
  test fails with the same message and the new one passes. The new test fails when the
  stand-in never stops, and when the time limit of the script no longer reaches the program.
- **Not shown**: load alone did not bring the fault back. The old test passed all 597 runs
  and the new one all 593, 16 at a time.
