# The macOS tests restore compiled dependencies - 25 December 2026

- **What was wrong**: `macos.yml` compiled every dependency on each run, because a cache on
  version tags needs a security exception.
- **What changed**: the cache is on for pull requests and `main`, off on tags, and saved by
  `main` only. The audit passes without an exception, and `tests/workflow_contract.rs` pins
  the inputs.
- **Not proven**: no version tag has run with it.
- **Verification**: recorded in pull request [457](https://github.com/tkomane/ignatius/pull/457).
