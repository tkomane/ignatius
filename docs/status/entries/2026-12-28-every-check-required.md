# Every check of a pull request is required - 28 December 2026

- **What changed**: the owner added `PostgreSQL 15`, `PostgreSQL 16`, `PostgreSQL 17` and
  `GitHub Actions security audit` to the rules of `main`, 21 checks in all. Each counts only
  when it comes from GitHub Actions, and `CodeQL` only from GitHub Advanced Security. Before,
  a commit status with the same name was enough.
  [Checks](../../operations/verification.md#required-gates-before-merging)
- **The guide** to the pipeline shows `0.1.0-rc.3`, the first version that went the whole
  new way: built without a shared cache, signed in a job of its own, and locked.
  [Guide](../../operations/pipeline.md)
- **Limit**: a new job is not required by itself, and GitHub does not ask for the QA sign-off.
- **Verification**: recorded in the pull request.
