# Fewer jobs, the same tests - 28 December 2026

- **What was wrong**:
  - `Test on macOS` was a job on a Linux machine that waited for the macOS tests and asked
    again when GitHub had no Mac. Since the tests moved to Intel Macs on 27 December 2026
    all 136 jobs got one, so it never had to. It still held a machine for as long as the
    tests ran, on every push.
  - A version tag ran `CI` and `macOS` again on a commit that had passed both on `main`.
  - The weekly run was red 14 times in a row because newer PostgreSQL images existed. A
    real advisory on 7 December 2026 was in the same red.
  - `dev-build.yml` was last used on 16 August 2026 and nothing referred to it.
- **What changed**: the macOS tests are the required check themselves. A run by hand has
  another name, so it never answers for that check. A tag starts only `release.yml`. A moved
  PostgreSQL image is a warning and a row in the summary, and the
  [release steps](../../operations/release.md#steps) ask for a look at it. An unreadable or
  invalid digest still fails. The gate, its script and `dev-build.yml` are gone, and so is
  one exception of the security audit.
- **Given up**: nothing asks for another Mac any more. If GitHub has no Intel Mac, the check
  does not pass and somebody has to press "Re-run failed jobs"
  ([verification](../../operations/verification.md#current-github-actions-coverage)).
- **Tried and not kept**: two macOS jobs side by side, one for the unit tests and one for
  the rest. One pair took 12.2 minutes against a median of 15.8 for the single job. In a
  second pair one half alone took 13.1, and in a third a Mac stood still until
  the limit of 30. It needs two
  of the five Macs that the account may use at once, so it was not worth the second job.
- **Verification**: recorded in the pull request.
