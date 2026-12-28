# A build is a third of its size, and the project says what it is for - 28 December 2026

- **What was wrong**: one worktree took 4.9 GB to build and test. About ninety test
  programs are linked one by one, a third of them with Ignatius inside, and each carried
  debug information and incremental state. Several worktrees filled the build disk, and
  12 GB had to be cleared by hand.
- **What changed**: `[profile.dev]` leaves both out. The folder is 1.5 GB, and the first
  build takes 181 s instead of 306 s. The
  [numbers and the way back](../../operations/local-development.md#what-a-build-leaves-on-disk)
  are in local development.
- **Found on the way and fixed**: the build identity tests compile a small crate of their
  own and did not say where. With `CARGO_BUILD_BUILD_DIR` set two of them failed, and
  with a shared build folder each run left three folders in it.
- **Considered and not done**, each measured on the same day:
  - Line tables only, as the Cargo guide advises: 2.1 GB. On a Mac the object files stay
    on disk to hold them.
  - `opt-level = 1`: 1.0 GB, but every full build takes about 50 s longer. It would also
    stop a release: the record of one accepts only level 0 for the packaging program.
  - One program for many test files: 60 of 90 files share a database, and tests in one
    program run at the same time. A new QA file now costs about 1.5 MB, or 15 MB and more
    when it uses the library.
  - A smaller release: 19.2 MB instead of 22.8 MB, without the function names that a
    crash report needs.
- **Also new**: the owner made beauty the driving force of the project. The constitution
  opens with [The fire](../../../.specify/memory/constitution.md#the-fire), version 1.6.0.
- **Still open**: Cargo does not remove the build folder of a deleted worktree when that
  folder is somewhere else. `cargo clean` has to run first.
- **Verification**: recorded in the pull request.
