# A red check means broken code - 27 December 2026

- **What was wrong**: the checks on GitHub turned red although the code was fine.
  - **No Mac**: GitHub cancels a job for Apple silicon that finds no machine within 15
    minutes, and reports a failure. That was 38 of the last 118 macOS jobs. The gate
    asked again, but the red run and its mail were already out.
  - **The next merge** cancelled the checks of the one before it on `main`.
  - **Dependabot**: each update of a crate failed on all platforms, because the licence
    texts still named the old version.
  - **Chance**: one test read an index that another test dropped at that moment, and one
    counted the server's own cleaning as a session.
- **What changed**: the macOS tests of every change run on an Intel Mac. Each commit of
  `main` keeps its own checks. The licence texts have to match only from the commit that
  starts a new version, and the release workflow still compares them before it builds.
  Both tests are fixed.
- **Given up**: a fault that only Apple silicon shows is not found with the change. The
  release steps start those tests by hand before a tag.
- **Still open**: a release build needs Apple silicon, so one can still wait or fail for
  want of a Mac, and is then started again.
- **Verification**: recorded in the pull request.
