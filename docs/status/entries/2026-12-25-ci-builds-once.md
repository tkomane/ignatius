# CI no longer compiles Ignatius twice - 25 December 2026

- **What was wrong**: `build.rs` ran `git status`, which wrote the `.git/index` that the
  script tells cargo to watch. The second cargo command after a checkout compiled all of
  Ignatius again.
- **What changed**: `build.rs`, the source check in `xtask` and one CLI test use
  `git --no-optional-locks status`.
- **Verification**: recorded in pull request [456](https://github.com/tkomane/ignatius/pull/456).
