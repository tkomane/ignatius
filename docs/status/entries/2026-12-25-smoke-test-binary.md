# The smoke test runs the binary that was tested - 25 December 2026

- **What was wrong**: the smoke test compiled a second Ignatius with other `serde_json`
  features.
- **What changed**: the smoke test and the guided ConPTY test run the binary that the job
  tested.
- **Given up**: Windows and macOS CI no longer compile Ignatius without `xtask`. Linux CI
  and `release.yml` do.
- **Verification**: recorded in pull request [458](https://github.com/tkomane/ignatius/pull/458).
