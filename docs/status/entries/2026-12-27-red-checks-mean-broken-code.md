# A red check means broken code - 27 December 2026

- **What was wrong**: the checks on GitHub turned red although the code was fine.
  - **No Mac**: GitHub cancels a job for Apple silicon that finds no machine within 15
    minutes, and reports a failure. That was 38 of the last 118 macOS jobs. The gate
    asked again, but the red run and its mail were already out.
  - **The next merge** cancelled the checks of the one before it on `main`.
  - **Dependabot**: each update of a crate failed on all platforms, because the licence
    texts still named the old version.
  - **Chance**: six tests read every index or table of the shared database, where another
    test could drop one at that moment, and one counted the server's own cleaning as a
    session. Two of the seven were seen to fail.
  - **Speed**: two tests held an unoptimised test build to the 100 ms that the released
    program has to meet, and a slow Mac missed it. Others typed after a fixed pause, or
    gave a step, a cancellation or a server a few seconds or less. With a tenth to
    a third of a processor, 48 tests failed that way.
  - **A pinned action**: a test repeated the commit of two actions, so an update of either
    by Dependabot would have failed.
- **What changed**: the macOS tests of every change run on an Intel Mac. Each commit of
  `main` keeps its own checks. The licence texts have to match only from the commit that
  starts a new version, and the release workflow still compares them before it builds.
  All of these tests are fixed. Those of the speed kind now wait until the screen or
  PostgreSQL shows what they need, and give up only after a long wait. A test build may
  take ten times the 100 ms, and the target for the released program stays.
- **Given up**: a fault that only Apple silicon shows is not found with the change. The
  release steps start those tests by hand before a tag.
- **Still open**: a release build needs Apple silicon, so one can still wait or fail for
  want of a Mac, and is then started again. The verification page lists what else can
  turn a check red while the code is fine.
- **Found on the way**: `index-advisor` and `snapshot capture` without `--schema` can end
  with "could not open relation" when somebody drops a table or an index while they read.
  Run them again. This change does not alter them.
- **Verification**: recorded in the pull request.
